//! RFC 793 / RFC 1122 zero-allocation TCP socket state machine with 32 KB sliding RX window.

use crate::wire::{TcpSegment, TCP_ACK, TCP_FIN, TCP_RST, TCP_SYN};

pub const MAX_TCP_SOCKETS: usize = 4;
pub const TCP_RX_BUF: usize = 32_768;
pub const TCP_TX_BUF: usize = 8_192;
pub const TCP_LOCAL_MSS: u16 = 1460;
pub(crate) const INITIAL_RTO_MS: u64 = 400;
pub(crate) const MAX_RTO_MS: u64 = 2_000;
pub(crate) const MAX_RETRIES: u8 = 8;

#[inline]
pub const fn seq_lt(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) < 0
}

#[inline]
pub const fn seq_le(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) <= 0
}

#[inline]
pub const fn seq_gt(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) > 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TcpState {
    Closed,
    SynSent,
    Established,
    FinWait1,
    FinWait2,
    CloseWait,
    Closing,
    LastAck,
}

/// Outbound TCP segment description produced by [`TcpSocketSlot::next_tx`].
pub struct TcpTxIntent {
    pub seq: u32,
    pub ack: u32,
    pub flags: u8,
    pub window: u16,
    pub mss_opt: Option<u16>,
    pub payload_off: usize,
    pub payload_len: usize,
}

pub struct TcpSocketSlot {
    pub in_use: bool,
    pub state: TcpState,
    pub local_port: u16,
    pub remote_ip: [u8; 4],
    pub remote_port: u16,

    // Sequence & flow-control state
    pub snd_una: u32,
    pub snd_nxt: u32,
    pub rcv_nxt: u32,
    pub peer_wnd: u16,
    pub peer_mss: u16,
    pub(crate) last_adv_wnd: u16,

    // Pending actions & retransmission timers
    pub(crate) syn_pending: bool,
    pub(crate) fin_pending: bool,
    pub(crate) fin_sent: bool,
    pub(crate) rst_received: bool,
    pub(crate) ack_pending: bool,
    pub(crate) retx_timer_ms: u64,
    pub(crate) rto_ms: u64,
    pub(crate) retries: u8,

    // 32 KB RX circular ring + 8 KB TX circular ring
    rx_buf: [u8; TCP_RX_BUF],
    rx_head: usize,
    rx_tail: usize,
    rx_len: usize,

    tx_buf: [u8; TCP_TX_BUF],
    tx_head: usize,
    tx_tail: usize,
    pub(crate) tx_len: usize,
}

impl TcpSocketSlot {
    pub const EMPTY: Self = Self {
        in_use: false,
        state: TcpState::Closed,
        local_port: 0,
        remote_ip: [0; 4],
        remote_port: 0,
        snd_una: 0,
        snd_nxt: 0,
        rcv_nxt: 0,
        peer_wnd: 0,
        peer_mss: 0,
        last_adv_wnd: 0,
        syn_pending: false,
        fin_pending: false,
        fin_sent: false,
        rst_received: false,
        ack_pending: false,
        retx_timer_ms: 0,
        rto_ms: 0,
        retries: 0,
        rx_buf: [0; TCP_RX_BUF],
        rx_head: 0,
        rx_tail: 0,
        rx_len: 0,
        tx_buf: [0; TCP_TX_BUF],
        tx_head: 0,
        tx_tail: 0,
        tx_len: 0,
    };

    pub fn reset(&mut self) {
        self.in_use = false;
        self.state = TcpState::Closed;
        self.local_port = 0;
        self.remote_ip = [0; 4];
        self.remote_port = 0;
        self.snd_una = 0;
        self.snd_nxt = 0;
        self.rcv_nxt = 0;
        self.peer_wnd = 1460;
        self.peer_mss = 1460;
        self.last_adv_wnd = TCP_RX_BUF as u16;
        self.syn_pending = false;
        self.fin_pending = false;
        self.fin_sent = false;
        self.rst_received = false;
        self.ack_pending = false;
        self.retx_timer_ms = 0;
        self.rto_ms = INITIAL_RTO_MS;
        self.retries = 0;
        self.rx_head = 0;
        self.rx_tail = 0;
        self.rx_len = 0;
        self.tx_head = 0;
        self.tx_tail = 0;
        self.tx_len = 0;
    }

    pub fn begin_connect(&mut self, local_port: u16, remote_ip: [u8; 4], remote_port: u16, iss: u32, now_ms: u64) {
        self.reset();
        self.in_use = true;
        self.state = TcpState::SynSent;
        self.local_port = local_port;
        self.remote_ip = remote_ip;
        self.remote_port = remote_port;
        self.snd_una = iss;
        self.snd_nxt = iss;
        self.syn_pending = true;
        self.retx_timer_ms = now_ms;
    }

    #[inline]
    pub const fn rx_available(&self) -> usize {
        self.rx_len
    }

    #[inline]
    pub const fn rcv_window(&self) -> u16 {
        let free = TCP_RX_BUF - self.rx_len;
        if free > 65_535 {
            65_535
        } else {
            free as u16
        }
    }

    #[inline]
    pub const fn is_readable_or_eof(&self) -> bool {
        self.rx_len > 0
            || self.rst_received
            || matches!(self.state, TcpState::CloseWait | TcpState::Closed)
    }

    #[inline]
    pub const fn is_eof(&self) -> bool {
        self.rx_len == 0 && matches!(self.state, TcpState::CloseWait | TcpState::Closed)
    }

    #[inline]
    pub const fn is_reset(&self) -> bool {
        self.rst_received
    }

    #[inline]
    pub const fn tx_pending_bytes(&self) -> usize {
        self.tx_len
    }

    /// Returns up to two contiguous ring-buffer slices for `[off..off+len]` of queued TX data.
    #[inline]
    pub fn tx_parts(&self, off: usize, len: usize) -> (&[u8], &[u8]) {
        let clamped_off = off.min(self.tx_len);
        let avail = len.min(self.tx_len - clamped_off);
        if avail == 0 {
            return (&[], &[]);
        }
        let start = (self.tx_tail + clamped_off) & (TCP_TX_BUF - 1);
        let first = avail.min(TCP_TX_BUF - start);
        let second = avail - first;
        (&self.tx_buf[start..start + first], &self.tx_buf[..second])
    }

    /// Appends up to free TX buffer space, returning bytes queued.
    pub fn queue_tx(&mut self, data: &[u8]) -> usize {
        if !matches!(self.state, TcpState::Established | TcpState::CloseWait) {
            return 0;
        }
        let free = TCP_TX_BUF - self.tx_len;
        let take = data.len().min(free);
        if take > 0 {
            let first = take.min(TCP_TX_BUF - self.tx_head);
            self.tx_buf[self.tx_head..self.tx_head + first].copy_from_slice(&data[..first]);
            if take > first {
                let rem = take - first;
                self.tx_buf[..rem].copy_from_slice(&data[first..take]);
            }
            self.tx_head = (self.tx_head + take) & (TCP_TX_BUF - 1);
            self.tx_len += take;
        }
        take
    }

    /// Copies buffered RX bytes into `dst` and schedules a window update ACK if needed.
    pub fn read_rx(&mut self, dst: &mut [u8]) -> usize {
        let take = dst.len().min(self.rx_len);
        if take == 0 {
            return 0;
        }
        let first = take.min(TCP_RX_BUF - self.rx_tail);
        dst[..first].copy_from_slice(&self.rx_buf[self.rx_tail..self.rx_tail + first]);
        if take > first {
            let rem = take - first;
            dst[first..take].copy_from_slice(&self.rx_buf[..rem]);
        }
        self.rx_tail = (self.rx_tail + take) % TCP_RX_BUF;
        self.rx_len -= take;

        let now_wnd = self.rcv_window();
        if self.state == TcpState::Established
            && ((self.last_adv_wnd < 4096 && now_wnd >= 8192)
                || now_wnd >= self.last_adv_wnd.saturating_add(8192))
        {
            self.ack_pending = true;
        }
        take
    }

    /// Initiates graceful active close (`FIN`).
    pub fn begin_close(&mut self, now_ms: u64) {
        match self.state {
            TcpState::Established => {
                self.state = TcpState::FinWait1;
                self.fin_pending = true;
                self.retx_timer_ms = now_ms;
            }
            TcpState::CloseWait => {
                self.state = TcpState::LastAck;
                self.fin_pending = true;
                self.retx_timer_ms = now_ms;
            }
            TcpState::SynSent => {
                self.state = TcpState::Closed;
            }
            _ => {}
        }
    }

    /// Processes a verified incoming TCP segment belonging to this socket.
    pub fn on_segment(&mut self, seg: &TcpSegment<'_>, now_ms: u64) {
        if (seg.flags & TCP_RST) != 0 {
            match self.state {
                TcpState::Closed => return,
                TcpState::SynSent => {
                    // RFC 793 §3.4: in SYN-SENT a RST is acceptable only if ACK matches SND.NXT.
                    if (seg.flags & TCP_ACK) == 0 || seg.ack != self.snd_nxt {
                        return;
                    }
                }
                _ => {
                    // RFC 793 / RFC 5961: RST sequence number must fall within the receive window.
                    let wnd = u32::from(self.rcv_window()).max(1);
                    if seq_lt(seg.seq, self.rcv_nxt)
                        || !seq_lt(seg.seq, self.rcv_nxt.wrapping_add(wnd))
                    {
                        return;
                    }
                }
            }
            self.rst_received = true;
            self.state = TcpState::Closed;
            self.tx_head = 0;
            self.tx_tail = 0;
            self.tx_len = 0;
            return;
        }

        match self.state {
            TcpState::SynSent => {
                if (seg.flags & (TCP_SYN | TCP_ACK)) == (TCP_SYN | TCP_ACK)
                    && seg.ack == self.snd_una.wrapping_add(1)
                {
                    self.snd_una = seg.ack;
                    self.snd_nxt = seg.ack;
                    self.rcv_nxt = seg.seq.wrapping_add(1);
                    self.peer_wnd = seg.window;
                    if let Some(mss) = seg.mss {
                        self.peer_mss = mss.clamp(536, TCP_LOCAL_MSS);
                    }
                    self.syn_pending = false;
                    self.retries = 0;
                    self.rto_ms = INITIAL_RTO_MS;
                    self.state = TcpState::Established;
                    self.ack_pending = true;
                }
            }
            TcpState::Established
            | TcpState::FinWait1
            | TcpState::FinWait2
            | TcpState::CloseWait
            | TcpState::Closing
            | TcpState::LastAck => {
                if (seg.flags & TCP_SYN) != 0 {
                    // Peer retransmitted SYN-ACK because our final handshake ACK was dropped.
                    self.ack_pending = true;
                }
                if (seg.flags & TCP_ACK) != 0 {
                    self.process_ack(seg.ack, seg.window, now_ms);
                }
                if !seg.payload.is_empty() {
                    self.ingest_rx_data(seg.seq, seg.payload);
                }
                if (seg.flags & TCP_FIN) != 0 {
                    let fin_seq = seg.seq.wrapping_add(seg.payload.len() as u32);
                    if fin_seq == self.rcv_nxt {
                        self.rcv_nxt = self.rcv_nxt.wrapping_add(1);
                        self.ack_pending = true;
                        match self.state {
                            TcpState::Established => self.state = TcpState::CloseWait,
                            // Simultaneous close: our FIN is still unacked until peer ACKs it.
                            TcpState::FinWait1 => self.state = TcpState::Closing,
                            TcpState::FinWait2 => self.state = TcpState::Closed,
                            _ => {}
                        }
                    } else {
                        // Out-of-order FIN: request missing bytes via duplicate ACK.
                        self.ack_pending = true;
                    }
                }
            }
            TcpState::Closed => {}
        }
    }

    fn process_ack(&mut self, ack: u32, peer_wnd: u16, now_ms: u64) {
        self.peer_wnd = peer_wnd;
        if seq_gt(ack, self.snd_una) && seq_le(ack, self.snd_nxt) {
            let delta = ack.wrapping_sub(self.snd_una) as usize;
            let data_acked = delta.min(self.tx_len);
            if data_acked > 0 {
                self.tx_tail = (self.tx_tail + data_acked) & (TCP_TX_BUF - 1);
                self.tx_len -= data_acked;
            }
            self.snd_una = ack;
            self.retries = 0;
            self.rto_ms = INITIAL_RTO_MS;
            self.retx_timer_ms = now_ms;

            if self.fin_sent && self.snd_una == self.snd_nxt {
                match self.state {
                    TcpState::FinWait1 => self.state = TcpState::FinWait2,
                    TcpState::Closing | TcpState::LastAck => self.state = TcpState::Closed,
                    _ => {}
                }
            }
        }
    }

    fn ingest_rx_data(&mut self, seq: u32, payload: &[u8]) {
        if seq_gt(seq, self.rcv_nxt) {
            // Out-of-order future segment: trigger fast retransmit with duplicate ACK.
            self.ack_pending = true;
            return;
        }
        let overlap = self.rcv_nxt.wrapping_sub(seq) as usize;
        if overlap >= payload.len() {
            // Pure duplicate segment: re-ACK current rcv_nxt.
            self.ack_pending = true;
            return;
        }
        let fresh = &payload[overlap..];
        let free = TCP_RX_BUF - self.rx_len;
        let take = fresh.len().min(free);
        if take > 0 {
            let first = take.min(TCP_RX_BUF - self.rx_head);
            self.rx_buf[self.rx_head..self.rx_head + first].copy_from_slice(&fresh[..first]);
            if take > first {
                let rem = take - first;
                self.rx_buf[..rem].copy_from_slice(&fresh[first..take]);
            }
            self.rx_head = (self.rx_head + take) % TCP_RX_BUF;
            self.rx_len += take;
            self.rcv_nxt = self.rcv_nxt.wrapping_add(take as u32);
        }
        self.ack_pending = true;
    }
}
