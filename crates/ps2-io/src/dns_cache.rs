//! Zero-allocation `#![no_std]` fixed-capacity LRU DNS A-record cache with TTL expiration.

use crate::net::Ipv4Addr;

#[derive(Clone, Copy)]
struct DnsEntry {
    host: [u8; 96],
    host_len: u8,
    ip: Ipv4Addr,
    expires_at: u64,
    last_used: u64,
    valid: bool,
}

impl DnsEntry {
    const EMPTY: Self = Self {
        host: [0; 96],
        host_len: 0,
        ip: Ipv4Addr::UNSPECIFIED,
        expires_at: 0,
        last_used: 0,
        valid: false,
    };

    #[inline]
    fn matches(&self, host: &[u8]) -> bool {
        self.valid
            && usize::from(self.host_len) == host.len()
            && self.host[..host.len()].eq_ignore_ascii_case(host)
    }
}

/// Fixed-capacity zero-alloc LRU cache for resolved IPv4 DNS entries.
pub struct DnsCache<const N: usize = 32> {
    entries: [DnsEntry; N],
    access_seq: u64,
}

impl<const N: usize> DnsCache<N> {
    pub const fn new() -> Self {
        Self {
            entries: [DnsEntry::EMPTY; N],
            access_seq: 1,
        }
    }

    pub fn clear(&mut self) {
        for e in &mut self.entries {
            e.valid = false;
        }
    }

    /// Removes any cached entry for `host` (e.g. after a TCP connect failure on a multi-A CDN).
    pub fn remove(&mut self, host: &str) {
        let h = host.trim().trim_end_matches('.').as_bytes();
        if h.is_empty() || h.len() > 96 {
            return;
        }
        for e in &mut self.entries {
            if e.matches(h) {
                e.valid = false;
            }
        }
    }

    /// Looks up a non-expired cached IPv4 address for `host` at monotonic timestamp `now_secs`.
    pub fn lookup(&mut self, host: &str, now_secs: u64) -> Option<Ipv4Addr> {
        let h = host.trim().trim_end_matches('.').as_bytes();
        if h.is_empty() || h.len() > 96 {
            return None;
        }
        for e in &mut self.entries {
            if e.matches(h) {
                if now_secs <= e.expires_at {
                    self.access_seq = self.access_seq.wrapping_add(1);
                    e.last_used = self.access_seq;
                    return Some(e.ip);
                }
                e.valid = false;
                return None;
            }
        }
        None
    }

    /// Inserts or refreshes `(host -> ip)` with clamped TTL (`30..=3600` seconds).
    pub fn insert(&mut self, host: &str, ip: Ipv4Addr, ttl_secs: u64, now_secs: u64) {
        let h = host.trim().trim_end_matches('.').as_bytes();
        if N == 0 || h.is_empty() || h.len() > 96 || ip == Ipv4Addr::UNSPECIFIED {
            return;
        }
        let ttl = ttl_secs.clamp(30, 3600);
        let expires_at = now_secs.saturating_add(ttl);
        self.access_seq = self.access_seq.wrapping_add(1);
        let seq = self.access_seq;

        // 1. Update existing entry if present
        for e in &mut self.entries {
            if e.matches(h) {
                e.ip = ip;
                e.expires_at = expires_at;
                e.last_used = seq;
                return;
            }
        }

        // 2. Prefer empty or expired slot, otherwise evict least-recently-used slot
        let mut victim = 0usize;
        let mut best_lru = u64::MAX;
        for (idx, e) in self.entries.iter().enumerate() {
            if !e.valid || now_secs > e.expires_at {
                victim = idx;
                break;
            }
            if e.last_used < best_lru {
                best_lru = e.last_used;
                victim = idx;
            }
        }

        let slot = &mut self.entries[victim];
        slot.host[..h.len()].copy_from_slice(h);
        slot.host_len = h.len() as u8;
        slot.ip = ip;
        slot.expires_at = expires_at;
        slot.last_used = seq;
        slot.valid = true;
    }
}

impl<const N: usize> Default for DnsCache<N> {
    fn default() -> Self {
        Self::new()
    }
}
