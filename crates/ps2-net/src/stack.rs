//! Unified pure-Rust `#![no_std]` TCP/IP/UDP/ARP/ICMP/DHCP stack for the PlayStation 2 EE.

use crate::arp::{
    build_arp_frame, parse_arp, route_next_hop, ArpCache, ARP_OP_REPLY, ARP_OP_REQUEST,
};
use crate::dhcp::{DhcpClient, DhcpLease, DhcpState, DHCP_CLIENT_PORT};
use crate::tcp::{TcpSocketSlot, TcpState, MAX_TCP_SOCKETS};
use crate::udp::{UdpSocketSlot, MAX_UDP_SOCKETS};
use crate::wire::{
    build_icmp_echo_reply, build_tcp_frame_parts, ipv4_eq, parse_ipv4, parse_tcp,
    verify_icmp_checksum, verify_udp_checksum, TcpOutParams, ETH_HDR_LEN, ETH_TYPE_ARP,
    ETH_TYPE_IPV4, IP_PROTO_ICMP, IP_PROTO_TCP, IP_PROTO_UDP, MAX_ETH_FRAME, UDP_HDR_LEN,
};
use crate::FrameDevice;

/// Socket transport type matching POSIX `SOCK_STREAM` / `SOCK_DGRAM`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackSocketKind {
    Tcp,
    Udp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackError {
    NotReady,
    NoFreeSockets,
    InvalidHandle,
    ConnectFailed,
    Timeout,
    IoFailed,
}

struct PendingIcmp {
    dst_mac: [u8; 6],
    dst_ip: [u8; 4],
    len: usize,
    buf: [u8; 128],
}

/// Socket file descriptor convention: `0..4` = TCP, `4..8` = UDP.
pub(crate) const UDP_FD_BASE: i32 = MAX_TCP_SOCKETS as i32;

pub struct NetStack {
    pub arp: ArpCache,
    pub dhcp: DhcpClient,
    pub(crate) tcp: [TcpSocketSlot; MAX_TCP_SOCKETS],
    pub(crate) udp: [UdpSocketSlot; MAX_UDP_SOCKETS],
    ip_id: u16,
    next_ephemeral_port: u16,
    iss_seed: u32,
    pub(crate) tx_scratch: [u8; MAX_ETH_FRAME],
}

impl NetStack {
    pub const fn new() -> Self {
        Self {
            arp: ArpCache::new(),
            dhcp: DhcpClient::new(),
            tcp: [TcpSocketSlot::EMPTY; MAX_TCP_SOCKETS],
            udp: [UdpSocketSlot::EMPTY; MAX_UDP_SOCKETS],
            ip_id: 0,
            next_ephemeral_port: 0,
            iss_seed: 0,
            tx_scratch: [0; MAX_ETH_FRAME],
        }
    }

    pub fn reset(&mut self) {
        self.arp.clear();
        self.dhcp = DhcpClient::new();
        for s in &mut self.tcp {
            s.reset();
        }
        for s in &mut self.udp {
            s.reset();
        }
    }

    /// Starts non-blocking DHCPv4 discovery on `dev`.
    pub fn start_dhcp(&mut self, dev: &mut impl FrameDevice, now_ms: u64) {
        self.arp.clear();
        let mac = dev.mac_addr();
        self.iss_seed = self.iss_seed.wrapping_add(
            u32::from_be_bytes([mac[2], mac[3], mac[4], mac[5]]) ^ (now_ms as u32),
        );
        self.dhcp.start(mac, now_ms);
        self.poll(dev, now_ms);
    }

    /// Configures a static IPv4 lease without running DHCP (handy for tests & LAN setups).
    pub fn set_static_lease(&mut self, lease: DhcpLease) {
        self.dhcp.lease = lease;
        self.dhcp.state = DhcpState::Bound;
    }

    #[inline]
    pub const fn lease(&self) -> DhcpLease {
        self.dhcp.lease
    }

    #[inline]
    pub const fn is_bound(&self) -> bool {
        self.dhcp.is_bound()
    }

    pub(crate) fn alloc_ip_id(&mut self) -> u16 {
        let id = self.ip_id;
        self.ip_id = self.ip_id.wrapping_add(1);
        id
    }

    fn alloc_port(&mut self) -> u16 {
        for _ in 0..16_000 {
            let p = if self.next_ephemeral_port < 49_152 {
                49_152
            } else {
                self.next_ephemeral_port
            };
            self.next_ephemeral_port = if p >= 64_999 { 49_152 } else { p + 1 };
            let used_tcp = self.tcp.iter().any(|s| s.in_use && s.local_port == p);
            let used_udp = self.udp.iter().any(|s| s.in_use && s.local_port == p);
            if !used_tcp && !used_udp {
                return p;
            }
        }
        self.next_ephemeral_port
    }

    pub(crate) fn next_iss(&mut self, now_ms: u64) -> u32 {
        self.iss_seed = self
            .iss_seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223)
            ^ ((now_ms as u32).wrapping_mul(250));
        self.iss_seed
    }

    /// Allocates a TCP (`0..4`) or UDP (`4..8`) socket handle.
    pub fn open_socket(&mut self, kind: StackSocketKind) -> Result<i32, StackError> {
        match kind {
            StackSocketKind::Tcp => {
                if let Some(i) = self.tcp.iter().position(|s| !s.in_use) {
                    let port = self.alloc_port();
                    let slot = &mut self.tcp[i];
                    slot.reset();
                    slot.in_use = true;
                    slot.local_port = port;
                    return Ok(i as i32);
                }
                Err(StackError::NoFreeSockets)
            }
            StackSocketKind::Udp => {
                if let Some(i) = self.udp.iter().position(|s| !s.in_use) {
                    let port = self.alloc_port();
                    let slot = &mut self.udp[i];
                    slot.reset();
                    slot.in_use = true;
                    slot.local_port = port;
                    return Ok(UDP_FD_BASE + i as i32);
                }
                Err(StackError::NoFreeSockets)
            }
        }
    }

    pub fn bind_socket(&mut self, fd: i32, port: u16) -> Result<(), StackError> {
        if (0..UDP_FD_BASE).contains(&fd) {
            let slot = &mut self.tcp[fd as usize];
            if !slot.in_use {
                return Err(StackError::InvalidHandle);
            }
            if port != 0 {
                slot.local_port = port;
            }
            Ok(())
        } else if fd >= UDP_FD_BASE && (fd - UDP_FD_BASE) < MAX_UDP_SOCKETS as i32 {
            let slot = &mut self.udp[(fd - UDP_FD_BASE) as usize];
            if !slot.in_use {
                return Err(StackError::InvalidHandle);
            }
            if port != 0 {
                slot.local_port = port;
            }
            Ok(())
        } else {
            Err(StackError::InvalidHandle)
        }
    }

    /// Drains RX Ethernet frames, runs ARP/DHCP/ICMP/UDP/TCP, and flushes pending outbound segments.
    pub fn poll(&mut self, dev: &mut impl FrameDevice, now_ms: u64) {
        let mac = dev.mac_addr();

        // 1. Drain RX frames from hardware/driver into local small batch and dispatch.
        // We handle each frame directly without extra allocation by borrowing via callback?
        // Since `rx_frames` borrows `dev` mutably, copy up to 4 frames per poll pass into a
        // small stack array or send replies right after rx finishes.
        let mut arp_replies: [([u8; 6], [u8; 4]); 4] = [([0; 6], [0; 4]); 4];
        let mut arp_reply_count = 0usize;
        let mut icmp_replies: [Option<PendingIcmp>; 4] = [None, None, None, None];
        let mut icmp_reply_count = 0usize;

        dev.rx_frames(|frame| {
            if frame.len() < ETH_HDR_LEN {
                return;
            }
            let src_mac = [frame[6], frame[7], frame[8], frame[9], frame[10], frame[11]];
            let etype = u16::from_be_bytes([frame[12], frame[13]]);
            let body = &frame[ETH_HDR_LEN..];

            if etype == ETH_TYPE_ARP {
                if let Some(arp) = parse_arp(body) {
                    self.arp.insert(arp.sender_ip, arp.sender_mac, now_ms);
                    if arp.op == ARP_OP_REQUEST
                        && self.dhcp.is_bound()
                        && ipv4_eq(arp.target_ip, self.dhcp.lease.ip)
                        && arp_reply_count < arp_replies.len()
                    {
                        arp_replies[arp_reply_count] = (arp.sender_mac, arp.sender_ip);
                        arp_reply_count += 1;
                    }
                }
                return;
            }

            if etype != ETH_TYPE_IPV4 {
                return;
            }
            let Some(ip) = parse_ipv4(body) else {
                return;
            };
            // Opportunistically learn sender's MAC ONLY for directly connected on-link peers
            // (never overwrite or seed the gateway MAC from arbitrary off-subnet frames).
            if !ipv4_eq(ip.src, [0; 4]) {
                if self.dhcp.is_bound() {
                    let hop = route_next_hop(
                        ip.src,
                        self.dhcp.lease.ip,
                        self.dhcp.lease.netmask,
                        self.dhcp.lease.gateway,
                    );
                    if ipv4_eq(hop, ip.src) {
                        self.arp.insert(ip.src, src_mac, now_ms);
                    }
                } else {
                    self.arp.insert(ip.src, src_mac, now_ms);
                }
            }

            let is_for_us = ipv4_eq(ip.dst, [255, 255, 255, 255])
                || (self.dhcp.is_bound() && ipv4_eq(ip.dst, self.dhcp.lease.ip));
            if !is_for_us && self.dhcp.is_bound() {
                return;
            }

            match ip.proto {
                IP_PROTO_ICMP => {
                    if self.dhcp.is_bound()
                        && ipv4_eq(ip.dst, self.dhcp.lease.ip)
                        && ip.payload.len() >= 8
                        && ip.payload[0] == 8
                        && ip.payload.len() <= 128
                        && verify_icmp_checksum(ip.payload)
                        && icmp_reply_count < icmp_replies.len()
                    {
                        let mut buf = [0u8; 128];
                        buf[..ip.payload.len()].copy_from_slice(ip.payload);
                        icmp_replies[icmp_reply_count] = Some(PendingIcmp {
                            dst_mac: src_mac,
                            dst_ip: ip.src,
                            len: ip.payload.len(),
                            buf,
                        });
                        icmp_reply_count += 1;
                    }
                }
                IP_PROTO_UDP => {
                    if ip.payload.len() < UDP_HDR_LEN {
                        return;
                    }
                    let src_port = u16::from_be_bytes([ip.payload[0], ip.payload[1]]);
                    let dst_port = u16::from_be_bytes([ip.payload[2], ip.payload[3]]);
                    let udp_len = usize::from(u16::from_be_bytes([ip.payload[4], ip.payload[5]]));
                    if udp_len < UDP_HDR_LEN || udp_len > ip.payload.len() {
                        return;
                    }
                    let udp_seg = &ip.payload[..udp_len];
                    if !verify_udp_checksum(ip.src, ip.dst, udp_seg) {
                        return;
                    }
                    let payload = &udp_seg[UDP_HDR_LEN..];
                    if dst_port == DHCP_CLIENT_PORT {
                        self.dhcp.on_udp_payload(payload, ip.src, now_ms);
                    } else {
                        for sock in &mut self.udp {
                            if sock.in_use && sock.local_port == dst_port {
                                sock.push_rx(ip.src, src_port, payload);
                            }
                        }
                    }
                }
                IP_PROTO_TCP => {
                    if !self.dhcp.is_bound() || !ipv4_eq(ip.dst, self.dhcp.lease.ip) {
                        return;
                    }
                    if let Some(seg) = parse_tcp(ip.src, ip.dst, ip.payload) {
                        for sock in &mut self.tcp {
                            if sock.in_use
                                && sock.local_port == seg.dst_port
                                && sock.remote_port == seg.src_port
                                && ipv4_eq(sock.remote_ip, ip.src)
                            {
                                sock.on_segment(&seg, now_ms);
                                break;
                            }
                        }
                    }
                }
                _ => {}
            }
        });

        // 2. Send queued ARP Replies / ICMP Echo Replies.
        for &(dst_mac, dst_ip) in &arp_replies[..arp_reply_count] {
            if let Some(len) = build_arp_frame(
                &mut self.tx_scratch,
                ARP_OP_REPLY,
                mac,
                self.dhcp.lease.ip,
                dst_mac,
                dst_ip,
            ) {
                let _ = dev.tx_frame(&self.tx_scratch[..len]);
            }
        }
        for icmp in icmp_replies[..icmp_reply_count].iter().flatten() {
            let ip_id = self.alloc_ip_id();
            if let Some(len) = build_icmp_echo_reply(
                &mut self.tx_scratch,
                icmp.dst_mac,
                mac,
                self.dhcp.lease.ip,
                icmp.dst_ip,
                ip_id,
                &icmp.buf[..icmp.len],
            ) {
                let _ = dev.tx_frame(&self.tx_scratch[..len]);
            }
        }

        // 3. Advance DHCP state machine when link is up (and re-discover if dynamic lease expired).
        if self.dhcp.is_lease_expired(now_ms) && dev.link_up() {
            self.dhcp.start(mac, now_ms);
        }
        if !self.dhcp.is_bound() && dev.link_up() {
            let ip_id = self.alloc_ip_id();
            if let Some(len) = self.dhcp.poll_tx(mac, now_ms, ip_id, &mut self.tx_scratch) {
                let _ = dev.tx_frame(&self.tx_scratch[..len]);
            }
        }

        // 4. Flush pending TCP segments across active sockets.
        if self.dhcp.is_bound() {
            self.flush_tcp_tx(dev, now_ms);
        }
    }

    fn flush_tcp_tx(&mut self, dev: &mut impl FrameDevice, now_ms: u64) {
        let mac = dev.mac_addr();
        let lease = self.dhcp.lease;
        for idx in 0..MAX_TCP_SOCKETS {
            if !self.tcp[idx].in_use
                || (self.tcp[idx].state == TcpState::Closed && !self.tcp[idx].ack_pending)
            {
                continue;
            }
            let remote_ip = self.tcp[idx].remote_ip;
            let hop = route_next_hop(remote_ip, lease.ip, lease.netmask, lease.gateway);
            let Some(dst_mac) = self.arp.lookup_at(hop, now_ms) else {
                continue;
            };
            // Send up to 3 segments per socket per poll pass (allows fast bursts).
            for _ in 0..3 {
                let Some(intent) = self.tcp[idx].next_tx(now_ms) else {
                    break;
                };
                let ip_id = self.alloc_ip_id();
                let params = TcpOutParams {
                    dst_mac,
                    src_mac: mac,
                    src_ip: lease.ip,
                    dst_ip: remote_ip,
                    src_port: self.tcp[idx].local_port,
                    dst_port: self.tcp[idx].remote_port,
                    seq: intent.seq,
                    ack: intent.ack,
                    flags: intent.flags,
                    window: intent.window,
                    mss_opt: intent.mss_opt,
                    ip_id,
                };
                let (part_a, part_b) =
                    self.tcp[idx].tx_parts(intent.payload_off, intent.payload_len);
                if let Some(len) =
                    build_tcp_frame_parts(&mut self.tx_scratch, &params, part_a, part_b)
                {
                    let _ = dev.tx_frame(&self.tx_scratch[..len]);
                }
            }
        }
    }
}

impl Default for NetStack {
    fn default() -> Self {
        Self::new()
    }
}
