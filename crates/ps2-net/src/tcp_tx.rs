//! Outbound TCP segment scheduler (SYN, sliding-window TX, RTO retransmission, FIN, ACK).

use crate::tcp::{
    TcpSocketSlot, TcpState, TcpTxIntent, INITIAL_RTO_MS, MAX_RETRIES, MAX_RTO_MS, TCP_LOCAL_MSS,
};
use crate::wire::{TCP_ACK, TCP_FIN, TCP_PSH, TCP_SYN};

impl TcpSocketSlot {
    /// Produces the next segment to transmit (new data, SYN, FIN, retransmit, or ACK).
    pub fn next_tx(&mut self, now_ms: u64) -> Option<TcpTxIntent> {
        let wnd = self.rcv_window();
        match self.state {
            TcpState::SynSent => {
                if self.syn_pending || now_ms.saturating_sub(self.retx_timer_ms) >= self.rto_ms {
                    if !self.syn_pending {
                        if self.retries >= MAX_RETRIES {
                            self.state = TcpState::Closed;
                            return None;
                        }
                        self.retries += 1;
                        self.rto_ms = (self.rto_ms * 2).min(MAX_RTO_MS);
                    }
                    self.syn_pending = false;
                    self.snd_nxt = self.snd_una.wrapping_add(1);
                    self.retx_timer_ms = now_ms;
                    self.last_adv_wnd = wnd;
                    return Some(TcpTxIntent {
                        seq: self.snd_una,
                        ack: 0,
                        flags: TCP_SYN,
                        window: wnd,
                        mss_opt: Some(TCP_LOCAL_MSS),
                        payload_off: 0,
                        payload_len: 0,
                    });
                }
                None
            }
            TcpState::Established
            | TcpState::CloseWait
            | TcpState::FinWait1
            | TcpState::Closing
            | TcpState::LastAck => {
                let inflight = self.snd_nxt.wrapping_sub(self.snd_una) as usize;
                // 1. Retransmit oldest unacked data/FIN on timeout (strictly bounded by `inflight`).
                if inflight > 0 && now_ms.saturating_sub(self.retx_timer_ms) >= self.rto_ms {
                    if self.retries >= MAX_RETRIES {
                        self.state = TcpState::Closed;
                        self.rst_received = true;
                        return None;
                    }
                    self.retries += 1;
                    self.rto_ms = (self.rto_ms * 2).min(MAX_RTO_MS);
                    self.retx_timer_ms = now_ms;
                    self.ack_pending = false;
                    self.last_adv_wnd = wnd;
                    let data_inflight = self.tx_len.min(inflight);
                    if data_inflight > 0 {
                        let max_seg = if self.peer_wnd == 0 {
                            1
                        } else {
                            usize::from(self.peer_mss)
                        };
                        let send_len = data_inflight.min(max_seg);
                        return Some(TcpTxIntent {
                            seq: self.snd_una,
                            ack: self.rcv_nxt,
                            flags: TCP_ACK | TCP_PSH,
                            window: wnd,
                            mss_opt: None,
                            payload_off: 0,
                            payload_len: send_len,
                        });
                    } else if self.fin_sent {
                        return Some(TcpTxIntent {
                            seq: self.snd_una,
                            ack: self.rcv_nxt,
                            flags: TCP_FIN | TCP_ACK,
                            window: wnd,
                            mss_opt: None,
                            payload_off: 0,
                            payload_len: 0,
                        });
                    }
                }

                // 2. Transmit unsent queued payload within peer window & MSS (with backed-off zero-window probe).
                if inflight < self.tx_len {
                    if self.peer_wnd == 0 {
                        if inflight == 0 && now_ms.saturating_sub(self.retx_timer_ms) >= self.rto_ms {
                            let seq = self.snd_nxt;
                            self.snd_nxt = self.snd_nxt.wrapping_add(1);
                            self.retx_timer_ms = now_ms;
                            self.rto_ms = (self.rto_ms * 2).min(MAX_RTO_MS);
                            self.ack_pending = false;
                            self.last_adv_wnd = wnd;
                            return Some(TcpTxIntent {
                                seq,
                                ack: self.rcv_nxt,
                                flags: TCP_ACK | TCP_PSH,
                                window: wnd,
                                mss_opt: None,
                                payload_off: 0,
                                payload_len: 1,
                            });
                        }
                    } else {
                        let eff_wnd = usize::from(self.peer_wnd);
                        if inflight < eff_wnd {
                            let avail = (self.tx_len - inflight)
                                .min(eff_wnd - inflight)
                                .min(usize::from(self.peer_mss));
                            if avail > 0 {
                                let seq = self.snd_nxt;
                                self.snd_nxt = self.snd_nxt.wrapping_add(avail as u32);
                                if inflight == 0 {
                                    self.retx_timer_ms = now_ms;
                                    self.rto_ms = INITIAL_RTO_MS;
                                }
                                self.ack_pending = false;
                                self.last_adv_wnd = wnd;
                                return Some(TcpTxIntent {
                                    seq,
                                    ack: self.rcv_nxt,
                                    flags: TCP_ACK | TCP_PSH,
                                    window: wnd,
                                    mss_opt: None,
                                    payload_off: inflight,
                                    payload_len: avail,
                                });
                            }
                        }
                    }
                }

                // 3. Transmit pending FIN once all queued TX data is sent.
                if self.fin_pending && !self.fin_sent && inflight >= self.tx_len {
                    let seq = self.snd_nxt;
                    self.snd_nxt = self.snd_nxt.wrapping_add(1);
                    self.fin_sent = true;
                    self.fin_pending = false;
                    self.ack_pending = false;
                    self.retx_timer_ms = now_ms;
                    self.last_adv_wnd = wnd;
                    return Some(TcpTxIntent {
                        seq,
                        ack: self.rcv_nxt,
                        flags: TCP_FIN | TCP_ACK,
                        window: wnd,
                        mss_opt: None,
                        payload_off: 0,
                        payload_len: 0,
                    });
                }

                // 4. Send pure ACK when RX data, FIN, duplicate, or window update occurred.
                if self.ack_pending {
                    self.ack_pending = false;
                    self.last_adv_wnd = wnd;
                    return Some(TcpTxIntent {
                        seq: self.snd_nxt,
                        ack: self.rcv_nxt,
                        flags: TCP_ACK,
                        window: wnd,
                        mss_opt: None,
                        payload_off: 0,
                        payload_len: 0,
                    });
                }
                None
            }
            TcpState::FinWait2 => {
                if self.ack_pending {
                    self.ack_pending = false;
                    self.last_adv_wnd = wnd;
                    return Some(TcpTxIntent {
                        seq: self.snd_nxt,
                        ack: self.rcv_nxt,
                        flags: TCP_ACK,
                        window: wnd,
                        mss_opt: None,
                        payload_off: 0,
                        payload_len: 0,
                    });
                }
                None
            }
            TcpState::Closed => {
                if self.ack_pending {
                    self.ack_pending = false;
                    self.last_adv_wnd = wnd;
                    return Some(TcpTxIntent {
                        seq: self.snd_nxt,
                        ack: self.rcv_nxt,
                        flags: TCP_ACK,
                        window: wnd,
                        mss_opt: None,
                        payload_off: 0,
                        payload_len: 0,
                    });
                }
                None
            }
        }
    }
}
