//! High-level synchronous socket operations (ARP resolve, connect, send, select, recv, close).

use crate::arp::{build_arp_frame, route_next_hop, ARP_OP_REQUEST};
use crate::stack::{NetStack, StackError, UDP_FD_BASE};
use crate::tcp::TcpState;
use crate::udp::MAX_UDP_SOCKETS;
use crate::wire::{build_tcp_frame, build_udp_frame, TcpOutParams, TCP_RST};
use crate::FrameDevice;

impl NetStack {
    /// Resolves `dst_ip` next-hop MAC via ARP, waiting up to `timeout_ms`.
    pub fn resolve_next_hop_mac(
        &mut self,
        dev: &mut impl FrameDevice,
        dst_ip: [u8; 4],
        timeout_ms: u64,
        now_ms: &mut impl FnMut() -> u64,
    ) -> Result<[u8; 6], StackError> {
        if !self.dhcp.is_bound() {
            return Err(StackError::NotReady);
        }
        let lease = self.dhcp.lease;
        let hop = route_next_hop(dst_ip, lease.ip, lease.netmask, lease.gateway);
        let start = now_ms();
        if let Some(mac) = self.arp.lookup_at(hop, start) {
            return Ok(mac);
        }
        let mut last_req: Option<u64> = None;
        let src_mac = dev.mac_addr();
        loop {
            let t = now_ms();
            if last_req.is_none_or(|prev| t.saturating_sub(prev) >= 250) {
                if let Some(len) = build_arp_frame(
                    &mut self.tx_scratch,
                    ARP_OP_REQUEST,
                    src_mac,
                    lease.ip,
                    [0; 6],
                    hop,
                ) {
                    let _ = dev.tx_frame(&self.tx_scratch[..len]);
                }
                last_req = Some(t);
            }
            self.poll(dev, t);
            if let Some(mac) = self.arp.lookup_at(hop, t) {
                return Ok(mac);
            }
            if t.saturating_sub(start) >= timeout_ms {
                return Err(StackError::Timeout);
            }
        }
    }

    /// Connects a TCP socket (performing ARP + 3-way handshake) or sets default UDP peer.
    pub fn connect_socket(
        &mut self,
        dev: &mut impl FrameDevice,
        fd: i32,
        remote_ip: [u8; 4],
        remote_port: u16,
        timeout_ms: u64,
        now_ms: &mut impl FnMut() -> u64,
    ) -> Result<(), StackError> {
        if !self.dhcp.is_bound() {
            return Err(StackError::NotReady);
        }
        if fd >= UDP_FD_BASE && (fd - UDP_FD_BASE) < MAX_UDP_SOCKETS as i32 {
            let slot = &mut self.udp[(fd - UDP_FD_BASE) as usize];
            if !slot.in_use {
                return Err(StackError::InvalidHandle);
            }
            slot.remote_ip = remote_ip;
            slot.remote_port = remote_port;
            let _ = self.resolve_next_hop_mac(dev, remote_ip, 1200, now_ms);
            return Ok(());
        }
        if !(0..UDP_FD_BASE).contains(&fd) || !self.tcp[fd as usize].in_use {
            return Err(StackError::InvalidHandle);
        }

        if self.resolve_next_hop_mac(dev, remote_ip, 2000, now_ms).is_err() {
            self.tcp[fd as usize].reset();
            return Err(StackError::ConnectFailed);
        }

        let t0 = now_ms();
        let iss = self.next_iss(t0);
        let lport = self.tcp[fd as usize].local_port;
        self.tcp[fd as usize].begin_connect(lport, remote_ip, remote_port, iss, t0);

        loop {
            let t = now_ms();
            self.poll(dev, t);
            match self.tcp[fd as usize].state {
                TcpState::Established => return Ok(()),
                TcpState::Closed => {
                    self.tcp[fd as usize].reset();
                    return Err(StackError::ConnectFailed);
                }
                _ => {}
            }
            if t.saturating_sub(t0) >= timeout_ms {
                self.tcp[fd as usize].reset();
                return Err(StackError::Timeout);
            }
        }
    }

    /// Sends data on a connected TCP or UDP socket.
    pub fn send_socket(
        &mut self,
        dev: &mut impl FrameDevice,
        fd: i32,
        data: &[u8],
        timeout_ms: u64,
        now_ms: &mut impl FnMut() -> u64,
    ) -> Result<usize, StackError> {
        if !self.dhcp.is_bound() {
            return Err(StackError::NotReady);
        }
        if data.is_empty() {
            return Ok(0);
        }
        if fd >= UDP_FD_BASE && (fd - UDP_FD_BASE) < MAX_UDP_SOCKETS as i32 {
            let slot = &self.udp[(fd - UDP_FD_BASE) as usize];
            if !slot.in_use || slot.remote_port == 0 {
                return Err(StackError::InvalidHandle);
            }
            let (lport, rip, rport) = (slot.local_port, slot.remote_ip, slot.remote_port);
            let dst_mac = self.resolve_next_hop_mac(dev, rip, 1500, now_ms)?;
            let ip_id = self.alloc_ip_id();
            let len = build_udp_frame(
                &mut self.tx_scratch,
                dst_mac,
                dev.mac_addr(),
                self.dhcp.lease.ip,
                rip,
                lport,
                rport,
                ip_id,
                data,
            )
            .ok_or(StackError::IoFailed)?;
            if dev.tx_frame(&self.tx_scratch[..len]) {
                return Ok(data.len());
            }
            return Err(StackError::IoFailed);
        }

        if !(0..UDP_FD_BASE).contains(&fd) || !self.tcp[fd as usize].in_use {
            return Err(StackError::InvalidHandle);
        }
        let start = now_ms();
        let mut sent = 0usize;
        while sent < data.len() {
            let t = now_ms();
            let queued = self.tcp[fd as usize].queue_tx(&data[sent..]);
            sent += queued;
            self.poll(dev, t);
            if self.tcp[fd as usize].is_reset() || self.tcp[fd as usize].state == TcpState::Closed {
                return if sent > 0 { Ok(sent) } else { Err(StackError::IoFailed) };
            }
            if sent < data.len() && t.saturating_sub(start) >= timeout_ms {
                return if sent > 0 { Ok(sent) } else { Err(StackError::Timeout) };
            }
        }
        self.poll(dev, now_ms());
        Ok(sent)
    }

    /// Waits up to `timeout_ms` until socket `fd` has readable bytes or reached clean EOF.
    pub fn select_read(
        &mut self,
        dev: &mut impl FrameDevice,
        fd: i32,
        timeout_ms: u64,
        now_ms: &mut impl FnMut() -> u64,
    ) -> Result<bool, StackError> {
        let start = now_ms();
        loop {
            let t = now_ms();
            self.poll(dev, t);
            let ready = if (0..UDP_FD_BASE).contains(&fd) && self.tcp[fd as usize].in_use {
                self.tcp[fd as usize].is_readable_or_eof()
            } else if fd >= UDP_FD_BASE && (fd - UDP_FD_BASE) < MAX_UDP_SOCKETS as i32 {
                let s = &self.udp[(fd - UDP_FD_BASE) as usize];
                if !s.in_use {
                    return Err(StackError::InvalidHandle);
                }
                s.has_data()
            } else {
                return Err(StackError::InvalidHandle);
            };
            if ready {
                return Ok(true);
            }
            if t.saturating_sub(start) >= timeout_ms {
                return Ok(false);
            }
        }
    }

    /// Reads currently buffered bytes (or `0` on clean TCP EOF) from socket `fd`.
    pub fn recv_socket(
        &mut self,
        dev: &mut impl FrameDevice,
        fd: i32,
        dst: &mut [u8],
        now_ms: u64,
    ) -> Result<usize, StackError> {
        self.poll(dev, now_ms);
        if fd >= UDP_FD_BASE && (fd - UDP_FD_BASE) < MAX_UDP_SOCKETS as i32 {
            let slot = &mut self.udp[(fd - UDP_FD_BASE) as usize];
            if !slot.in_use {
                return Err(StackError::InvalidHandle);
            }
            return Ok(slot.pop_rx(dst).unwrap_or(0));
        }
        if !(0..UDP_FD_BASE).contains(&fd) || !self.tcp[fd as usize].in_use {
            return Err(StackError::InvalidHandle);
        }
        let n = self.tcp[fd as usize].read_rx(dst);
        if n > 0 {
            self.poll(dev, now_ms);
            return Ok(n);
        }
        // Check RST before EOF: an aborted connection transitions to `Closed` with `rst_received`,
        // which must surface `IoFailed` instead of being masked as clean EOF (`Ok(0)`).
        if self.tcp[fd as usize].is_reset() {
            return Err(StackError::IoFailed);
        }
        if self.tcp[fd as usize].is_eof() {
            return Ok(0);
        }
        Err(StackError::Timeout)
    }

    /// Closes a TCP (sending clean `FIN`/`RST`) or UDP socket and frees its slot.
    pub fn close_socket(
        &mut self,
        dev: &mut impl FrameDevice,
        fd: i32,
        now_ms: &mut impl FnMut() -> u64,
    ) {
        if fd >= UDP_FD_BASE && (fd - UDP_FD_BASE) < MAX_UDP_SOCKETS as i32 {
            self.udp[(fd - UDP_FD_BASE) as usize].reset();
            return;
        }
        if !(0..UDP_FD_BASE).contains(&fd) || !self.tcp[fd as usize].in_use {
            return;
        }
        let t0 = now_ms();
        if matches!(
            self.tcp[fd as usize].state,
            TcpState::Established | TcpState::CloseWait
        ) {
            self.tcp[fd as usize].begin_close(t0);
            for _ in 0..256 {
                let t = now_ms();
                self.poll(dev, t);
                if self.tcp[fd as usize].state == TcpState::Closed || t.saturating_sub(t0) >= 60 {
                    break;
                }
            }
        } else if self.tcp[fd as usize].state == TcpState::SynSent && self.dhcp.is_bound() {
            let lease = self.dhcp.lease;
            let hop = route_next_hop(
                self.tcp[fd as usize].remote_ip,
                lease.ip,
                lease.netmask,
                lease.gateway,
            );
            if let Some(dst_mac) = self.arp.lookup(hop) {
                let ip_id = self.alloc_ip_id();
                let params = TcpOutParams {
                    dst_mac,
                    src_mac: dev.mac_addr(),
                    src_ip: lease.ip,
                    dst_ip: self.tcp[fd as usize].remote_ip,
                    src_port: self.tcp[fd as usize].local_port,
                    dst_port: self.tcp[fd as usize].remote_port,
                    seq: self.tcp[fd as usize].snd_nxt,
                    ack: 0,
                    flags: TCP_RST,
                    window: 0,
                    mss_opt: None,
                    ip_id,
                };
                if let Some(len) = build_tcp_frame(&mut self.tx_scratch, &params, &[]) {
                    let _ = dev.tx_frame(&self.tx_scratch[..len]);
                }
            }
        }
        self.tcp[fd as usize].reset();
    }
}
