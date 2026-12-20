//! Zero-allocation `#![no_std]` RFC 1035 DNS A-record resolver over UDP (`PS2IPS`).

use crate::net::{Ipv4Addr, NetError};

pub const DNS_CLOUDFLARE: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);
pub const DNS_GOOGLE: Ipv4Addr = Ipv4Addr::new(8, 8, 8, 8);

/// Encodes a standard RFC 1035 IPv4 (`TYPE=A`, `CLASS=IN`) DNS query packet into `out`.
pub fn encode_dns_query(tx_id: u16, host: &str, out: &mut [u8]) -> Result<usize, NetError> {
    let trimmed = host.trim().trim_end_matches('.');
    if trimmed.is_empty() || trimmed.len() > 253 || out.len() < 12 + trimmed.len() + 6 {
        return Err(NetError::InvalidAddress);
    }

    // 12-byte DNS header: ID, Flags=0x0100 (RD=1), QDCOUNT=1, AN/NS/AR=0
    out[0..2].copy_from_slice(&tx_id.to_be_bytes());
    out[2..4].copy_from_slice(&0x0100u16.to_be_bytes());
    out[4..6].copy_from_slice(&1u16.to_be_bytes());
    out[6..12].fill(0);

    let mut pos = 12usize;
    for label in trimmed.split('.') {
        if label.is_empty() || label.len() > 63 || pos + 1 + label.len() >= out.len() {
            return Err(NetError::InvalidAddress);
        }
        out[pos] = label.len() as u8;
        pos += 1;
        out[pos..pos + label.len()].copy_from_slice(label.as_bytes());
        pos += label.len();
    }
    if pos + 5 > out.len() {
        return Err(NetError::InvalidAddress);
    }
    out[pos] = 0; // root label
    pos += 1;
    out[pos..pos + 2].copy_from_slice(&1u16.to_be_bytes()); // QTYPE = A
    out[pos + 2..pos + 4].copy_from_slice(&1u16.to_be_bytes()); // QCLASS = IN
    Ok(pos + 4)
}

fn skip_dns_name(pkt: &[u8], mut pos: usize) -> Option<usize> {
    let mut guard = 0usize;
    while pos < pkt.len() && guard < 128 {
        let len = pkt[pos];
        if len == 0 {
            return Some(pos + 1);
        }
        let kind = len & 0xC0;
        if kind == 0xC0 {
            if pos + 2 > pkt.len() {
                return None;
            }
            let ptr = (((len & 0x3F) as usize) << 8) | (pkt[pos + 1] as usize);
            return (ptr < pkt.len()).then_some(pos + 2);
        }
        if kind != 0 {
            return None;
        }
        pos = pos.checked_add(1 + (len as usize))?;
        guard += 1;
    }
    None
}

/// Verifies that the DNS wire name at `pos` matches `expected_host` (case-insensitive RFC 1035).
fn dns_question_matches(pkt: &[u8], mut pos: usize, expected_host: &str) -> bool {
    let trimmed = expected_host.trim().trim_end_matches('.');
    for label in trimmed.split('.') {
        if pos >= pkt.len() {
            return false;
        }
        let len = usize::from(pkt[pos]);
        if len != label.len() || pos + 1 + len > pkt.len() {
            return false;
        }
        if !pkt[pos + 1..pos + 1 + len].eq_ignore_ascii_case(label.as_bytes()) {
            return false;
        }
        pos += 1 + len;
    }
    pos < pkt.len() && pkt[pos] == 0
}

/// Decodes the first IPv4 A-record and its TTL (seconds) from a raw RFC 1035 DNS response packet,
/// rejecting truncated (`TC=1`) packets and optionally verifying the echoed question name.
pub fn decode_dns_response_for_host(
    pkt: &[u8],
    expected_tx_id: u16,
    expected_host: Option<&str>,
) -> Result<(Ipv4Addr, u32), NetError> {
    if pkt.len() < 12 {
        return Err(NetError::IoFailed);
    }
    let tx_id = u16::from_be_bytes([pkt[0], pkt[1]]);
    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
    // Require matching TXID, QR=1 (response), TC=0 (not truncated), RCODE=0 (no error).
    if tx_id != expected_tx_id
        || (flags & 0x8000) == 0
        || (flags & 0x0200) != 0
        || (flags & 0x000F) != 0
    {
        return Err(NetError::InvalidAddress);
    }
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;
    if expected_host.is_some() && qdcount != 1 {
        return Err(NetError::InvalidAddress);
    }

    let mut pos = 12usize;
    for q_idx in 0..qdcount {
        if q_idx == 0 {
            if let Some(host) = expected_host {
                if !dns_question_matches(pkt, pos, host) {
                    return Err(NetError::InvalidAddress);
                }
            }
        }
        pos = skip_dns_name(pkt, pos).ok_or(NetError::IoFailed)?;
        if pos + 4 > pkt.len() {
            return Err(NetError::IoFailed);
        }
        pos += 4;
    }

    for _ in 0..ancount {
        pos = skip_dns_name(pkt, pos).ok_or(NetError::IoFailed)?;
        if pos + 10 > pkt.len() {
            return Err(NetError::IoFailed);
        }
        let rtype = u16::from_be_bytes([pkt[pos], pkt[pos + 1]]);
        let rclass = u16::from_be_bytes([pkt[pos + 2], pkt[pos + 3]]);
        let ttl = u32::from_be_bytes([pkt[pos + 4], pkt[pos + 5], pkt[pos + 6], pkt[pos + 7]]);
        let rdlen = u16::from_be_bytes([pkt[pos + 8], pkt[pos + 9]]) as usize;
        pos += 10;
        if pos + rdlen > pkt.len() {
            return Err(NetError::IoFailed);
        }
        if rtype == 1 && rclass == 1 && rdlen == 4 {
            return Ok((
                Ipv4Addr::new(pkt[pos], pkt[pos + 1], pkt[pos + 2], pkt[pos + 3]),
                ttl,
            ));
        }
        pos += rdlen;
    }

    Err(NetError::InvalidAddress)
}

/// Decodes the first IPv4 A-record and its TTL (seconds) from a raw RFC 1035 DNS response packet.
pub fn decode_dns_response_with_ttl(pkt: &[u8], expected_tx_id: u16) -> Result<(Ipv4Addr, u32), NetError> {
    decode_dns_response_for_host(pkt, expected_tx_id, None)
}

/// Decodes the first IPv4 A-record from a raw RFC 1035 DNS response packet.
pub fn decode_dns_response(pkt: &[u8], expected_tx_id: u16) -> Result<Ipv4Addr, NetError> {
    decode_dns_response_with_ttl(pkt, expected_tx_id).map(|(ip, _)| ip)
}

/// Resolves an IPv4 literal or domain name (`"info.cern.ch"`) via UDP DNS, returning `(ip, ttl_secs)`.
pub fn resolve_host_with_ttl(host: &str) -> Result<(Ipv4Addr, u32), NetError> {
    let trimmed = host.trim();
    if let Ok(ip) = Ipv4Addr::parse(trimmed) {
        return Ok((ip, 3600));
    }
    if trimmed.eq_ignore_ascii_case("localhost") {
        return Ok((Ipv4Addr::LOCALHOST, 3600));
    }

    #[cfg(target_arch = "mips")]
    {
        use crate::net::hw::{
            ps2ips_connect, ps2ips_disconnect, ps2ips_dns_getserver, ps2ips_getconfig, ps2ips_recv,
            ps2ips_select_read, ps2ips_send, ps2ips_socket,
        };
        use crate::net::{SocketAddrV4, SocketKind};

        let mut servers = [Ipv4Addr::UNSPECIFIED; 5];
        let mut count = 0usize;
        let mut push_server = |ip: Ipv4Addr| {
            if ip == Ipv4Addr::UNSPECIFIED || servers[..count].contains(&ip) {
                return;
            }
            if count < servers.len() {
                servers[count] = ip;
                count += 1;
            }
        };

        if let Ok(d0) = ps2ips_dns_getserver(0) {
            push_server(d0);
        }
        if let Ok(d1) = ps2ips_dns_getserver(1) {
            push_server(d1);
        }
        if let Ok(cfg) = ps2ips_getconfig("sm0") {
            push_server(Ipv4Addr(cfg.gw));
        }
        push_server(DNS_CLOUDFLARE);
        push_server(DNS_GOOGLE);

        static DNS_TX_SEQ: ps2_hal::critical::CriticalCell<u16> =
            ps2_hal::critical::CriticalCell::new(0x5250);
        let mut qbuf = [0u8; 300];
        let mut rbuf = [0u8; 512];

        for (idx, &server) in servers[..count].iter().enumerate() {
            let seq = DNS_TX_SEQ.with(|s| {
                *s = s.wrapping_add(1);
                *s
            });
            let t0 = ps2_hal::timer::read_channel_counter16(ps2_hal::timer::TimerChannel::Timer0);
            let t1 = ps2_hal::timer::read_channel_counter16(ps2_hal::timer::TimerChannel::Timer1);
            let name_mix = ps2_formats::fnv1a_32(trimmed.as_bytes()) as u16;
            let tx_id = seq
                .wrapping_mul(0x9E37)
                ^ t0
                ^ t1.rotate_left(7)
                ^ name_mix
                ^ (idx as u16);
            let qlen = encode_dns_query(tx_id, trimmed, &mut qbuf)?;
            let Ok(fd) = ps2ips_socket(SocketKind::UdpDatagram) else {
                continue;
            };
            let res = (|| {
                ps2ips_connect(fd, SocketAddrV4::new(server, 53))?;
                ps2ips_send(fd, &qbuf[..qlen])?;
                // Drain up to 4 stale UDP packets before giving up on this server.
                for attempt in 0..4 {
                    let wait_ms = if attempt == 0 { 1800 } else { 400 };
                    if !ps2ips_select_read(fd, wait_ms)? {
                        return Err(NetError::Timeout);
                    }
                    let n = ps2ips_recv(fd, &mut rbuf)?;
                    if let Ok(found) = decode_dns_response_for_host(&rbuf[..n], tx_id, Some(trimmed)) {
                        return Ok(found);
                    }
                }
                Err(NetError::InvalidAddress)
            })();
            ps2ips_disconnect(fd);
            if let Ok(found) = res {
                return Ok(found);
            }
        }
        Err(NetError::DnsFailed)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        Err(NetError::NotInitialized)
    }
}

/// Resolves an IPv4 literal or domain name (`"info.cern.ch"`) via UDP DNS (`1.1.1.1` / `8.8.8.8`).
pub fn resolve_host(host: &str) -> Result<Ipv4Addr, NetError> {
    resolve_host_with_ttl(host).map(|(ip, _)| ip)
}
