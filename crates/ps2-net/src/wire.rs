//! Zero-allocation Ethernet II, ARP, IPv4, ICMP, UDP, and TCP wire codecs + RFC 1071 checksums.

pub const ETH_HDR_LEN: usize = 14;
pub const IPV4_MIN_HDR_LEN: usize = 20;
pub const UDP_HDR_LEN: usize = 8;
pub const TCP_MIN_HDR_LEN: usize = 20;
pub const MAX_ETH_FRAME: usize = 1518;

pub const ETH_TYPE_IPV4: u16 = 0x0800;
pub const ETH_TYPE_ARP: u16 = 0x0806;

pub const IP_PROTO_ICMP: u8 = 1;
pub const IP_PROTO_TCP: u8 = 6;
pub const IP_PROTO_UDP: u8 = 17;

pub const BROADCAST_MAC: [u8; 6] = [0xFF; 6];

pub const TCP_FIN: u8 = 0x01;
pub const TCP_SYN: u8 = 0x02;
pub const TCP_RST: u8 = 0x04;
pub const TCP_PSH: u8 = 0x08;
pub const TCP_ACK: u8 = 0x10;

/// Canonical 32-bit IPv4 equality safe against 64-bit R5900 unaligned `lwl`/`lwr` upper-half artifacts.
#[inline]
pub fn ipv4_eq(a: [u8; 4], b: [u8; 4]) -> bool {
    let x = u32::from_ne_bytes(a);
    let y = u32::from_ne_bytes(b);
    core::hint::black_box(x.wrapping_sub(y)) == 0
}

/// Accumulates 16-bit big-endian words into a 32-bit one's-complement sum (bounds-check-free 32-bit chunks).
#[inline]
pub fn checksum_accum(mut sum: u32, data: &[u8]) -> u32 {
    let (chunks, rem) = data.as_chunks::<4>();
    for c in chunks {
        let hi = u32::from(u16::from_be_bytes([c[0], c[1]]));
        let lo = u32::from(u16::from_be_bytes([c[2], c[3]]));
        sum += hi + lo;
    }
    let mut i = 0usize;
    if rem.len() >= 2 {
        sum += u32::from(u16::from_be_bytes([rem[0], rem[1]]));
        i = 2;
    }
    if i < rem.len() {
        sum += u32::from(rem[i]) << 8;
    }
    sum
}

/// Folds a 32-bit accumulator into a 16-bit RFC 1071 one's-complement checksum.
#[inline]
pub fn checksum_finalize(mut sum: u32) -> u16 {
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

#[inline]
pub fn ipv4_checksum(header: &[u8]) -> u16 {
    checksum_finalize(checksum_accum(0, header))
}

/// Computes the IPv4 pseudo-header + transport payload checksum (TCP or UDP).
pub fn transport_checksum(src: [u8; 4], dst: [u8; 4], proto: u8, segment: &[u8]) -> u16 {
    let mut sum = 0u32;
    sum = checksum_accum(sum, &src);
    sum = checksum_accum(sum, &dst);
    sum += u32::from(proto);
    sum += segment.len() as u32;
    sum = checksum_accum(sum, segment);
    checksum_finalize(sum)
}

/// Verifies an IPv4 UDP segment checksum (`0x0000` is permitted per RFC 768 on IPv4).
#[inline]
pub fn verify_udp_checksum(src: [u8; 4], dst: [u8; 4], udp_seg: &[u8]) -> bool {
    if udp_seg.len() < UDP_HDR_LEN {
        return false;
    }
    let raw_csum = u16::from_be_bytes([udp_seg[6], udp_seg[7]]);
    if raw_csum == 0 {
        return true;
    }
    transport_checksum(src, dst, IP_PROTO_UDP, udp_seg) == 0
}

/// Verifies an ICMP message checksum (RFC 792).
#[inline]
pub fn verify_icmp_checksum(icmp: &[u8]) -> bool {
    icmp.len() >= 8 && ipv4_checksum(icmp) == 0
}

/// Writes an Ethernet II header into `out[0..14]`.
#[inline]
pub fn write_eth_header(out: &mut [u8], dst: [u8; 6], src: [u8; 6], ethertype: u16) {
    out[0..6].copy_from_slice(&dst);
    out[6..12].copy_from_slice(&src);
    out[12..14].copy_from_slice(&ethertype.to_be_bytes());
}

/// Parsed IPv4 packet view borrowing directly from an Ethernet frame slice.
pub struct Ipv4Packet<'a> {
    pub src: [u8; 4],
    pub dst: [u8; 4],
    pub proto: u8,
    pub payload: &'a [u8],
}

/// Parses an IPv4 packet from the payload after the 14-byte Ethernet header.
pub fn parse_ipv4(bytes: &[u8]) -> Option<Ipv4Packet<'_>> {
    if bytes.len() < IPV4_MIN_HDR_LEN {
        return None;
    }
    if (bytes[0] >> 4) != 4 {
        return None;
    }
    let ihl = usize::from(bytes[0] & 0x0F) * 4;
    let total_len = usize::from(u16::from_be_bytes([bytes[2], bytes[3]]));
    if ihl < IPV4_MIN_HDR_LEN || total_len < ihl || total_len > bytes.len() {
        return None;
    }
    // Reject non-zero fragment offsets (we handle unfragmented MTU-sized frames).
    let frag = u16::from_be_bytes([bytes[6], bytes[7]]) & 0x3FFF;
    if frag != 0 {
        return None;
    }
    if ipv4_checksum(&bytes[..ihl]) != 0 {
        return None;
    }
    Some(Ipv4Packet {
        src: [bytes[12], bytes[13], bytes[14], bytes[15]],
        dst: [bytes[16], bytes[17], bytes[18], bytes[19]],
        proto: bytes[9],
        payload: &bytes[ihl..total_len],
    })
}

/// Writes a 20-byte IPv4 header into `out[0..20]` with RFC 1071 checksum.
pub fn write_ipv4_header(
    out: &mut [u8],
    src: [u8; 4],
    dst: [u8; 4],
    proto: u8,
    ip_id: u16,
    payload_len: usize,
) {
    let total_len = (IPV4_MIN_HDR_LEN + payload_len) as u16;
    out[0] = 0x45;
    out[1] = 0;
    out[2..4].copy_from_slice(&total_len.to_be_bytes());
    out[4..6].copy_from_slice(&ip_id.to_be_bytes());
    out[6..8].copy_from_slice(&0x4000u16.to_be_bytes()); // Don't Fragment
    out[8] = 64; // TTL
    out[9] = proto;
    out[10..12].fill(0);
    out[12..16].copy_from_slice(&src);
    out[16..20].copy_from_slice(&dst);
    let csum = ipv4_checksum(&out[..20]);
    out[10..12].copy_from_slice(&csum.to_be_bytes());
}

/// Encodes a complete Ethernet II + IPv4 + UDP frame into `out`, returning total byte length.
#[allow(clippy::too_many_arguments)]
pub fn build_udp_frame(
    out: &mut [u8],
    dst_mac: [u8; 6],
    src_mac: [u8; 6],
    src_ip: [u8; 4],
    dst_ip: [u8; 4],
    src_port: u16,
    dst_port: u16,
    ip_id: u16,
    payload: &[u8],
) -> Option<usize> {
    let total = ETH_HDR_LEN + IPV4_MIN_HDR_LEN + UDP_HDR_LEN + payload.len();
    if total > out.len() || total > MAX_ETH_FRAME {
        return None;
    }
    write_eth_header(out, dst_mac, src_mac, ETH_TYPE_IPV4);
    write_ipv4_header(
        &mut out[ETH_HDR_LEN..ETH_HDR_LEN + IPV4_MIN_HDR_LEN],
        src_ip,
        dst_ip,
        IP_PROTO_UDP,
        ip_id,
        UDP_HDR_LEN + payload.len(),
    );
    let udp_off = ETH_HDR_LEN + IPV4_MIN_HDR_LEN;
    let udp_len = (UDP_HDR_LEN + payload.len()) as u16;
    out[udp_off..udp_off + 2].copy_from_slice(&src_port.to_be_bytes());
    out[udp_off + 2..udp_off + 4].copy_from_slice(&dst_port.to_be_bytes());
    out[udp_off + 4..udp_off + 6].copy_from_slice(&udp_len.to_be_bytes());
    out[udp_off + 6..udp_off + 8].fill(0);
    out[udp_off + UDP_HDR_LEN..total].copy_from_slice(payload);
    let csum = transport_checksum(src_ip, dst_ip, IP_PROTO_UDP, &out[udp_off..total]);
    let final_csum = if csum == 0 { 0xFFFF } else { csum };
    out[udp_off + 6..udp_off + 8].copy_from_slice(&final_csum.to_be_bytes());
    Some(total)
}

/// Parsed TCP segment header + payload view.
pub struct TcpSegment<'a> {
    pub src_port: u16,
    pub dst_port: u16,
    pub seq: u32,
    pub ack: u32,
    pub flags: u8,
    pub window: u16,
    pub mss: Option<u16>,
    pub payload: &'a [u8],
}

/// Parses and checksum-verifies a TCP segment inside an IPv4 packet.
pub fn parse_tcp<'a>(src_ip: [u8; 4], dst_ip: [u8; 4], seg: &'a [u8]) -> Option<TcpSegment<'a>> {
    if seg.len() < TCP_MIN_HDR_LEN {
        return None;
    }
    let data_off = usize::from(seg[12] >> 4) * 4;
    if data_off < TCP_MIN_HDR_LEN || data_off > seg.len() {
        return None;
    }
    if transport_checksum(src_ip, dst_ip, IP_PROTO_TCP, seg) != 0 {
        return None;
    }
    // Scan TCP options for MSS (kind=2, len=4).
    let mut mss = None;
    let mut opt = TCP_MIN_HDR_LEN;
    while opt < data_off {
        let kind = seg[opt];
        if kind == 0 {
            break;
        }
        if kind == 1 {
            opt += 1;
            continue;
        }
        if opt + 1 >= data_off {
            break;
        }
        let olen = usize::from(seg[opt + 1]);
        if olen < 2 || opt + olen > data_off {
            break;
        }
        if kind == 2 && olen == 4 {
            mss = Some(u16::from_be_bytes([seg[opt + 2], seg[opt + 3]]));
        }
        opt += olen;
    }
    Some(TcpSegment {
        src_port: u16::from_be_bytes([seg[0], seg[1]]),
        dst_port: u16::from_be_bytes([seg[2], seg[3]]),
        seq: u32::from_be_bytes([seg[4], seg[5], seg[6], seg[7]]),
        ack: u32::from_be_bytes([seg[8], seg[9], seg[10], seg[11]]),
        flags: seg[13],
        window: u16::from_be_bytes([seg[14], seg[15]]),
        mss,
        payload: &seg[data_off..],
    })
}

/// Parameters for encoding an outgoing TCP segment inside an Ethernet II + IPv4 frame.
pub struct TcpOutParams {
    pub dst_mac: [u8; 6],
    pub src_mac: [u8; 6],
    pub src_ip: [u8; 4],
    pub dst_ip: [u8; 4],
    pub src_port: u16,
    pub dst_port: u16,
    pub seq: u32,
    pub ack: u32,
    pub flags: u8,
    pub window: u16,
    pub mss_opt: Option<u16>,
    pub ip_id: u16,
}

/// Encodes a complete Ethernet II + IPv4 + TCP frame into `out`, returning total byte length.
pub fn build_tcp_frame(out: &mut [u8], p: &TcpOutParams, payload: &[u8]) -> Option<usize> {
    build_tcp_frame_parts(out, p, payload, &[])
}

/// Encodes a complete Ethernet II + IPv4 + TCP frame from two ring-buffer payload slices without extra copies.
pub fn build_tcp_frame_parts(
    out: &mut [u8],
    p: &TcpOutParams,
    part_a: &[u8],
    part_b: &[u8],
) -> Option<usize> {
    let tcp_hdr_len = if p.mss_opt.is_some() { 24 } else { 20 };
    let payload_len = part_a.len() + part_b.len();
    let total = ETH_HDR_LEN + IPV4_MIN_HDR_LEN + tcp_hdr_len + payload_len;
    if total > out.len() || total > MAX_ETH_FRAME {
        return None;
    }
    write_eth_header(out, p.dst_mac, p.src_mac, ETH_TYPE_IPV4);
    write_ipv4_header(
        &mut out[ETH_HDR_LEN..ETH_HDR_LEN + IPV4_MIN_HDR_LEN],
        p.src_ip,
        p.dst_ip,
        IP_PROTO_TCP,
        p.ip_id,
        tcp_hdr_len + payload_len,
    );
    let tcp_off = ETH_HDR_LEN + IPV4_MIN_HDR_LEN;
    out[tcp_off..tcp_off + 2].copy_from_slice(&p.src_port.to_be_bytes());
    out[tcp_off + 2..tcp_off + 4].copy_from_slice(&p.dst_port.to_be_bytes());
    out[tcp_off + 4..tcp_off + 8].copy_from_slice(&p.seq.to_be_bytes());
    out[tcp_off + 8..tcp_off + 12].copy_from_slice(&p.ack.to_be_bytes());
    out[tcp_off + 12] = ((tcp_hdr_len / 4) as u8) << 4;
    out[tcp_off + 13] = p.flags;
    out[tcp_off + 14..tcp_off + 16].copy_from_slice(&p.window.to_be_bytes());
    out[tcp_off + 16..tcp_off + 20].fill(0);
    if let Some(mss) = p.mss_opt {
        out[tcp_off + 20] = 2;
        out[tcp_off + 21] = 4;
        out[tcp_off + 22..tcp_off + 24].copy_from_slice(&mss.to_be_bytes());
    }
    let p0 = tcp_off + tcp_hdr_len;
    let p1 = p0 + part_a.len();
    out[p0..p1].copy_from_slice(part_a);
    out[p1..total].copy_from_slice(part_b);
    let csum = transport_checksum(p.src_ip, p.dst_ip, IP_PROTO_TCP, &out[tcp_off..total]);
    out[tcp_off + 16..tcp_off + 18].copy_from_slice(&csum.to_be_bytes());
    Some(total)
}

/// Builds an ICMP Echo Reply frame directly from a received ICMP Echo Request.
pub fn build_icmp_echo_reply(
    out: &mut [u8],
    dst_mac: [u8; 6],
    src_mac: [u8; 6],
    src_ip: [u8; 4],
    dst_ip: [u8; 4],
    ip_id: u16,
    req_icmp: &[u8],
) -> Option<usize> {
    if req_icmp.len() < 8 || req_icmp[0] != 8 {
        return None;
    }
    let total = ETH_HDR_LEN + IPV4_MIN_HDR_LEN + req_icmp.len();
    if total > out.len() || total > MAX_ETH_FRAME {
        return None;
    }
    write_eth_header(out, dst_mac, src_mac, ETH_TYPE_IPV4);
    write_ipv4_header(
        &mut out[ETH_HDR_LEN..ETH_HDR_LEN + IPV4_MIN_HDR_LEN],
        src_ip,
        dst_ip,
        IP_PROTO_ICMP,
        ip_id,
        req_icmp.len(),
    );
    let off = ETH_HDR_LEN + IPV4_MIN_HDR_LEN;
    out[off..total].copy_from_slice(req_icmp);
    out[off] = 0; // Echo Reply
    out[off + 2] = 0;
    out[off + 3] = 0;
    let csum = ipv4_checksum(&out[off..total]);
    out[off + 2..off + 4].copy_from_slice(&csum.to_be_bytes());
    Some(total)
}
