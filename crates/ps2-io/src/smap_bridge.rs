//! Emotion Engine client for RustedPS2's native SMAP Ethernet bridge (`rps2-smap.irx`).
//!
//! Provides raw Ethernet II frame TX, batched 4-frame RX over SIF RPC (`0x5250_0002`),
//! and lightweight `#![no_std]` DHCP Discover/Offer helpers for live hardware bring-up.

pub use ps2_iop::smap_proto::{
    for_each_rx_frame, smap_link, smap_op, SmapFrameHeader, SmapInfoReply, SmapRxBatchHeader,
    SmapTxReply, SMAP_MAX_ETH_FRAME, SMAP_MIN_ETH_FRAME, SMAP_RX_BATCH_BUF_BYTES,
    SMAP_TX_BUF_BYTES,
};

use ps2_iop::ring::RPS2_PROTO_MAGIC;

use crate::iop_bridge::BridgeError;

/// Encodes a `TX_FRAME` request (`SmapFrameHeader` + raw Ethernet frame) into `buf`.
pub fn encode_tx_frame(seq: u32, frame: &[u8], buf: &mut [u8]) -> Result<usize, BridgeError> {
    let hdr_sz = core::mem::size_of::<SmapFrameHeader>();
    if !(SMAP_MIN_ETH_FRAME..=SMAP_MAX_ETH_FRAME).contains(&frame.len())
        || buf.len() < hdr_sz + frame.len()
    {
        return Err(BridgeError::BufferTooSmall);
    }
    let hdr = SmapFrameHeader {
        magic: RPS2_PROTO_MAGIC,
        frame_len: frame.len() as u16,
        flags: 0,
        seq,
        _reserved: 0,
    };
    unsafe {
        core::ptr::write_unaligned(buf.as_mut_ptr().cast::<SmapFrameHeader>(), hdr);
    }
    buf[hdr_sz..hdr_sz + frame.len()].copy_from_slice(frame);
    Ok(hdr_sz + frame.len())
}

/// Computes an RFC 1071 one's-complement internet checksum over `bytes`.
pub fn ipv4_header_checksum(bytes: &[u8]) -> u16 {
    let mut sum = 0u32;
    let mut i = 0usize;
    while i + 1 < bytes.len() {
        sum += u32::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
        i += 2;
    }
    if i < bytes.len() {
        sum += u32::from(bytes[i]) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// Builds a standards-compliant RFC 2131 / RFC 1542 DHCP Discover broadcast frame (`342` bytes).
pub fn build_dhcp_discover_frame(src_mac: [u8; 6], xid: u32, out: &mut [u8]) -> Option<usize> {
    const ETH_LEN: usize = 14;
    const IP_LEN: usize = 20;
    const UDP_LEN: usize = 8;
    const BOOTP_LEN: usize = 300;
    const TOTAL: usize = ETH_LEN + IP_LEN + UDP_LEN + BOOTP_LEN;
    if out.len() < TOTAL {
        return None;
    }
    out[..TOTAL].fill(0);

    // Ethernet II header: Broadcast dst, our MAC src, EtherType 0x0800 (IPv4)
    out[0..6].fill(0xFF);
    out[6..12].copy_from_slice(&src_mac);
    out[12..14].copy_from_slice(&0x0800u16.to_be_bytes());

    // IPv4 header (0.0.0.0 -> 255.255.255.255, UDP = 17)
    let ip = &mut out[ETH_LEN..ETH_LEN + IP_LEN];
    ip[0] = 0x45;
    ip[2..4].copy_from_slice(&((IP_LEN + UDP_LEN + BOOTP_LEN) as u16).to_be_bytes());
    ip[4..6].copy_from_slice(&(xid as u16).to_be_bytes());
    ip[8] = 64;
    ip[9] = 17;
    ip[16..20].fill(0xFF);
    let csum = ipv4_header_checksum(ip);
    ip[10..12].copy_from_slice(&csum.to_be_bytes());

    // UDP header (68 -> 67, checksum 0 allowed in IPv4)
    let udp = &mut out[ETH_LEN + IP_LEN..ETH_LEN + IP_LEN + UDP_LEN];
    udp[0..2].copy_from_slice(&68u16.to_be_bytes());
    udp[2..4].copy_from_slice(&67u16.to_be_bytes());
    udp[4..6].copy_from_slice(&((UDP_LEN + BOOTP_LEN) as u16).to_be_bytes());

    // BOOTP / DHCP payload (300 bytes per RFC 1542 minimum)
    let bootp = &mut out[ETH_LEN + IP_LEN + UDP_LEN..TOTAL];
    bootp[0] = 1; // BOOTREQUEST
    bootp[1] = 1; // Ethernet
    bootp[2] = 6; // MAC len
    bootp[4..8].copy_from_slice(&xid.to_be_bytes());
    bootp[10..12].copy_from_slice(&0x8000u16.to_be_bytes()); // Broadcast reply flag
    bootp[28..34].copy_from_slice(&src_mac);
    // DHCP magic cookie: 99.130.83.99
    bootp[236..240].copy_from_slice(&[99, 130, 83, 99]);
    // Option 53: DHCP Message Type = Discover (1)
    bootp[240..243].copy_from_slice(&[53, 1, 1]);
    // Option 61: Client Identifier (hwtype=1 + MAC)
    bootp[243..246].copy_from_slice(&[61, 7, 1]);
    bootp[246..252].copy_from_slice(&src_mac);
    // Option 55: Parameter Request List (Subnet, Router, DNS)
    bootp[252..257].copy_from_slice(&[55, 3, 1, 3, 6]);
    // Option 255: End
    bootp[257] = 255;

    Some(TOTAL)
}

/// Parses an Ethernet II frame for a DHCP Offer matching `expected_xid`, returning `yiaddr`.
pub fn parse_dhcp_offer_ip(frame: &[u8], expected_xid: u32) -> Option<[u8; 4]> {
    if frame.len() < 14 + 20 + 8 + 240 {
        return None;
    }
    if u16::from_be_bytes([frame[12], frame[13]]) != 0x0800 {
        return None;
    }
    let ip = &frame[14..];
    if (ip[0] >> 4) != 4 || ip[9] != 17 {
        return None;
    }
    let ihl = usize::from(ip[0] & 0x0F) * 4;
    if ihl < 20 || ip.len() < ihl + 8 + 240 {
        return None;
    }
    let udp = &ip[ihl..];
    let dst_port = u16::from_be_bytes([udp[2], udp[3]]);
    if dst_port != 68 {
        return None;
    }
    let bootp = &udp[8..];
    if bootp[0] != 2 {
        return None;
    }
    let xid = u32::from_be_bytes([bootp[4], bootp[5], bootp[6], bootp[7]]);
    if xid != expected_xid || bootp[236..240] != [99, 130, 83, 99] {
        return None;
    }
    let yiaddr = [bootp[16], bootp[17], bootp[18], bootp[19]];
    if yiaddr == [0; 4] {
        return None;
    }
    Some(yiaddr)
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use core::mem::size_of;
    use core::ptr::read_unaligned;

    use ps2_hal::syscall::{flush_cache, CacheOp};
    use ps2_iop::ring::{service_id, RPS2_PROTO_MAGIC};

    use super::{
        encode_tx_frame, for_each_rx_frame, smap_op, SmapInfoReply, SmapRxBatchHeader, SmapTxReply,
        SMAP_RX_BATCH_BUF_BYTES, SMAP_TX_BUF_BYTES,
    };
    use crate::iop_bridge::BridgeError;
    use crate::sif_rpc_hw::hw::{AlignedDmaBuf, SifRpcClient};

    static SMAP_CLIENT: SifRpcClient = SifRpcClient::new();
    static SMAP_TX: AlignedDmaBuf<[u8; SMAP_TX_BUF_BYTES]> =
        AlignedDmaBuf::new([0; SMAP_TX_BUF_BYTES]);
    /// Dedicated control/TX reply buffer so re-entrant `tx_raw_frame` calls inside `rx_raw_batch`'s
    /// `on_frame` callback never overwrite the live RX batch buffer.
    static SMAP_CTRL_RX: AlignedDmaBuf<[u8; 64]> = AlignedDmaBuf::new([0; 64]);
    static SMAP_RX: AlignedDmaBuf<[u8; SMAP_RX_BATCH_BUF_BYTES]> =
        AlignedDmaBuf::new([0; SMAP_RX_BATCH_BUF_BYTES]);
    /// Cached 64-byte-aligned staging buffer (`+2` byte lead so IPv4/TCP headers at `+14` sit at
    /// 4-byte-aligned offsets `+16/+36` in L1 D-cache, avoiding uncached `lwl`/`lwr` reads).
    static SMAP_RX_STAGE: AlignedDmaBuf<[u8; 2 + super::SMAP_MAX_ETH_FRAME]> =
        AlignedDmaBuf::new([0; 2 + super::SMAP_MAX_ETH_FRAME]);

    /// Binds to RustedPS2's native `rps2-smap.irx` Ethernet bridge (`0x5250_0002`).
    pub fn bind_smap_bridge() -> Result<bool, BridgeError> {
        Ok(SMAP_CLIENT.bind_once(service_id::NET_FRAME_BRIDGE)?)
    }

    /// Queries live MAC, PHY link status, speed/duplex, and TX/RX/IRQ telemetry.
    pub fn query_smap_info() -> Result<SmapInfoReply, BridgeError> {
        let reply_len = size_of::<SmapInfoReply>();
        let reply = SMAP_TX.with_uncached(|_, tx_phys| {
            SMAP_CTRL_RX.with_uncached(|rx_uc, rx_phys| {
                SMAP_CLIENT.call_uncached(
                    service_id::NET_FRAME_BRIDGE,
                    smap_op::GET_INFO,
                    tx_phys,
                    16,
                    rx_phys,
                    reply_len,
                )?;
                Ok::<SmapInfoReply, BridgeError>(unsafe {
                    read_unaligned(rx_uc.cast::<SmapInfoReply>())
                })
            })
        })?;
        if reply.magic != RPS2_PROTO_MAGIC {
            return Err(BridgeError::BadMagic);
        }
        Ok(reply)
    }

    /// Sends one raw Ethernet II frame (`14..=1518` bytes) through `rps2-smap.irx`.
    pub fn tx_raw_frame(seq: u32, frame: &[u8]) -> Result<SmapTxReply, BridgeError> {
        let reply = SMAP_TX.with_cached(|tx, tx_phys| {
            let total = encode_tx_frame(seq, frame, tx)?;
            let aligned = (total + 15) & !15;
            flush_cache(CacheOp::WritebackDcache);
            SMAP_CTRL_RX.with_uncached(|rx_uc, rx_phys| {
                SMAP_CLIENT.call_uncached(
                    service_id::NET_FRAME_BRIDGE,
                    smap_op::TX_FRAME,
                    tx_phys,
                    aligned,
                    rx_phys,
                    size_of::<SmapTxReply>(),
                )?;
                Ok::<SmapTxReply, BridgeError>(unsafe {
                    read_unaligned(rx_uc.cast::<SmapTxReply>())
                })
            })
        })?;
        if reply.magic != RPS2_PROTO_MAGIC {
            return Err(BridgeError::BadMagic);
        }
        Ok(reply)
    }

    /// Drains up to 4 queued Ethernet frames in a single SIF RPC burst, invoking `on_frame` for each.
    pub fn rx_raw_batch<F: FnMut(&[u8])>(mut on_frame: F) -> Result<SmapRxBatchHeader, BridgeError> {
        SMAP_RX.with_uncached(|rx_uc_ptr, rx_phys| {
            SMAP_TX.with_uncached(|_, tx_phys| {
                SMAP_CLIENT.call_uncached(
                    service_id::NET_FRAME_BRIDGE,
                    smap_op::RX_BATCH,
                    tx_phys,
                    16,
                    rx_phys,
                    SMAP_RX_BATCH_BUF_BYTES,
                )
            })?;
            let rx_uc = unsafe {
                core::slice::from_raw_parts(rx_uc_ptr.cast::<u8>(), SMAP_RX_BATCH_BUF_BYTES)
            };
            SMAP_RX_STAGE.with_cached(|stage, _| {
                for_each_rx_frame(rx_uc, |raw| {
                    let n = raw.len().min(super::SMAP_MAX_ETH_FRAME);
                    stage[2..2 + n].copy_from_slice(&raw[..n]);
                    on_frame(&stage[2..2 + n]);
                })
                .ok_or(BridgeError::BadMagic)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dhcp_discover_builds_valid_ipv4_checksum_and_parses_offer() {
        let mac = [0x00, 0x04, 0x1F, 0x82, 0x1D, 0xA2];
        let xid = 0x5250_5332;
        let mut frame = [0u8; 360];
        let len = build_dhcp_discover_frame(mac, xid, &mut frame).unwrap();
        assert_eq!(len, 342);
        // Valid RFC 1071 IPv4 header checksum sums to 0 over the 20-byte header.
        assert_eq!(ipv4_header_checksum(&frame[14..34]), 0);

        // Mutate into a synthetic DHCP Offer from router (port 67 -> 68, op=2, yiaddr=10.0.2.15).
        frame[34..36].copy_from_slice(&67u16.to_be_bytes());
        frame[36..38].copy_from_slice(&68u16.to_be_bytes());
        frame[42] = 2; // BOOTREPLY
        frame[42 + 16..42 + 20].copy_from_slice(&[10, 0, 2, 15]);
        assert_eq!(parse_dhcp_offer_ip(&frame[..len], xid), Some([10, 0, 2, 15]));
        assert_eq!(parse_dhcp_offer_ip(&frame[..len], xid ^ 1), None);
    }
}
