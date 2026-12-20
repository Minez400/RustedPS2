//! IPv4 Address Resolution Protocol (RFC 826) cache and frame builder.

use crate::wire::{ipv4_eq, write_eth_header, BROADCAST_MAC, ETH_HDR_LEN, ETH_TYPE_ARP};

pub const ARP_PKT_LEN: usize = 28;
pub const ARP_FRAME_LEN: usize = ETH_HDR_LEN + ARP_PKT_LEN;
pub const ARP_OP_REQUEST: u16 = 1;
pub const ARP_OP_REPLY: u16 = 2;
pub const ARP_TTL_MS: u64 = 120_000;

const ARP_SLOTS: usize = 16;

#[derive(Clone, Copy)]
struct ArpEntry {
    ip: [u8; 4],
    mac: [u8; 6],
    last_seen_ms: u64,
    valid: bool,
}

impl ArpEntry {
    const EMPTY: Self = Self {
        ip: [0; 4],
        mac: [0; 6],
        last_seen_ms: 0,
        valid: false,
    };
}

/// 16-entry ARP table with LRU eviction.
pub struct ArpCache {
    entries: [ArpEntry; ARP_SLOTS],
}

impl ArpCache {
    pub const fn new() -> Self {
        Self {
            entries: [ArpEntry::EMPTY; ARP_SLOTS],
        }
    }

    pub fn clear(&mut self) {
        self.entries = [ArpEntry::EMPTY; ARP_SLOTS];
    }

    pub fn lookup(&self, ip: [u8; 4]) -> Option<[u8; 6]> {
        if ipv4_eq(ip, [255, 255, 255, 255]) {
            return Some(BROADCAST_MAC);
        }
        for e in &self.entries {
            if e.valid && ipv4_eq(e.ip, ip) {
                return Some(e.mac);
            }
        }
        None
    }

    /// Looks up `ip` in the ARP cache, ignoring entries older than [`ARP_TTL_MS`].
    pub fn lookup_at(&self, ip: [u8; 4], now_ms: u64) -> Option<[u8; 6]> {
        if ipv4_eq(ip, [255, 255, 255, 255]) {
            return Some(BROADCAST_MAC);
        }
        for e in &self.entries {
            if e.valid && ipv4_eq(e.ip, ip) && now_ms.saturating_sub(e.last_seen_ms) <= ARP_TTL_MS {
                return Some(e.mac);
            }
        }
        None
    }

    pub fn insert(&mut self, ip: [u8; 4], mac: [u8; 6], now_ms: u64) {
        // Reject unspecified/broadcast IPv4 and zero/multicast Ethernet MACs.
        if ipv4_eq(ip, [0; 4])
            || ipv4_eq(ip, [255, 255, 255, 255])
            || mac == [0; 6]
            || (mac[0] & 0x01) != 0
        {
            return;
        }
        let mut oldest_idx = 0usize;
        let mut oldest_ms = u64::MAX;
        for (i, e) in self.entries.iter_mut().enumerate() {
            if e.valid && ipv4_eq(e.ip, ip) {
                e.mac = mac;
                e.last_seen_ms = now_ms;
                return;
            }
            if !e.valid {
                *e = ArpEntry {
                    ip,
                    mac,
                    last_seen_ms: now_ms,
                    valid: true,
                };
                return;
            }
            if e.last_seen_ms < oldest_ms {
                oldest_ms = e.last_seen_ms;
                oldest_idx = i;
            }
        }
        self.entries[oldest_idx] = ArpEntry {
            ip,
            mac,
            last_seen_ms: now_ms,
            valid: true,
        };
    }
}

impl Default for ArpCache {
    fn default() -> Self {
        Self::new()
    }
}

/// Computes the next-hop IPv4 address (either `dst` on-link or `gateway` off-link).
#[inline]
pub fn route_next_hop(dst: [u8; 4], local_ip: [u8; 4], netmask: [u8; 4], gw: [u8; 4]) -> [u8; 4] {
    if ipv4_eq(dst, [255, 255, 255, 255]) {
        return dst;
    }
    let same_subnet = (0..4).all(|i| (dst[i] & netmask[i]) == (local_ip[i] & netmask[i]));
    if same_subnet || ipv4_eq(gw, [0; 4]) {
        dst
    } else {
        gw
    }
}

/// Builds a 42-byte Ethernet II ARP Request or Reply frame into `out`.
pub fn build_arp_frame(
    out: &mut [u8],
    op: u16,
    src_mac: [u8; 6],
    src_ip: [u8; 4],
    dst_mac: [u8; 6],
    dst_ip: [u8; 4],
) -> Option<usize> {
    if out.len() < ARP_FRAME_LEN {
        return None;
    }
    let eth_dst = if op == ARP_OP_REQUEST {
        BROADCAST_MAC
    } else {
        dst_mac
    };
    write_eth_header(out, eth_dst, src_mac, ETH_TYPE_ARP);
    let a = &mut out[ETH_HDR_LEN..ARP_FRAME_LEN];
    a[0..2].copy_from_slice(&1u16.to_be_bytes()); // Ethernet
    a[2..4].copy_from_slice(&0x0800u16.to_be_bytes()); // IPv4
    a[4] = 6;
    a[5] = 4;
    a[6..8].copy_from_slice(&op.to_be_bytes());
    a[8..14].copy_from_slice(&src_mac);
    a[14..18].copy_from_slice(&src_ip);
    a[18..24].copy_from_slice(&dst_mac);
    a[24..28].copy_from_slice(&dst_ip);
    Some(ARP_FRAME_LEN)
}

/// Parsed IPv4-over-Ethernet ARP packet.
pub struct ArpPacket {
    pub op: u16,
    pub sender_mac: [u8; 6],
    pub sender_ip: [u8; 4],
    pub target_ip: [u8; 4],
}

pub fn parse_arp(payload: &[u8]) -> Option<ArpPacket> {
    if payload.len() < ARP_PKT_LEN {
        return None;
    }
    let htype = u16::from_be_bytes([payload[0], payload[1]]);
    let ptype = u16::from_be_bytes([payload[2], payload[3]]);
    if htype != 1 || ptype != 0x0800 || payload[4] != 6 || payload[5] != 4 {
        return None;
    }
    Some(ArpPacket {
        op: u16::from_be_bytes([payload[6], payload[7]]),
        sender_mac: [
            payload[8],
            payload[9],
            payload[10],
            payload[11],
            payload[12],
            payload[13],
        ],
        sender_ip: [payload[14], payload[15], payload[16], payload[17]],
        target_ip: [payload[24], payload[25], payload[26], payload[27]],
    })
}
