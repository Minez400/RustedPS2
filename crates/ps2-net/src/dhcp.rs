//! Zero-allocation RFC 2131 / RFC 1542 4-way DHCPv4 client (`Discover -> Offer -> Request -> ACK`).

use crate::wire::{build_udp_frame, ipv4_eq, BROADCAST_MAC};

pub const DHCP_CLIENT_PORT: u16 = 68;
pub const DHCP_SERVER_PORT: u16 = 67;
const DHCP_COOKIE: [u8; 4] = [99, 130, 83, 99];
const BOOTP_LEN: usize = 300;

const MSG_DISCOVER: u8 = 1;
const MSG_OFFER: u8 = 2;
const MSG_REQUEST: u8 = 3;
const MSG_ACK: u8 = 5;
const MSG_NAK: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DhcpState {
    Idle,
    Discovering,
    Requesting,
    Bound,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DhcpLease {
    pub ip: [u8; 4],
    pub netmask: [u8; 4],
    pub gateway: [u8; 4],
    pub dns: [[u8; 4]; 2],
    pub server_id: [u8; 4],
}

pub struct DhcpClient {
    pub state: DhcpState,
    pub lease: DhcpLease,
    mac: [u8; 6],
    xid: u32,
    offered_ip: [u8; 4],
    offered_server: [u8; 4],
    last_tx_ms: Option<u64>,
    lease_secs: u32,
    bound_at_ms: u64,
    attempts: u8,
}

impl DhcpClient {
    pub const fn new() -> Self {
        Self {
            state: DhcpState::Idle,
            lease: DhcpLease {
                ip: [0; 4],
                netmask: [0; 4],
                gateway: [0; 4],
                dns: [[0; 4]; 2],
                server_id: [0; 4],
            },
            mac: [0; 6],
            xid: 0,
            offered_ip: [0; 4],
            offered_server: [0; 4],
            last_tx_ms: None,
            lease_secs: 0,
            bound_at_ms: 0,
            attempts: 0,
        }
    }

    /// Starts (or restarts) a DHCPv4 discovery handshake.
    pub fn start(&mut self, mac: [u8; 6], now_ms: u64) {
        self.mac = mac;
        self.xid = u32::from_be_bytes([mac[2], mac[3], mac[4], mac[5]])
            ^ 0x5250_5332
            ^ (now_ms as u32);
        if self.xid == 0 {
            self.xid = 0x5250_5332;
        }
        self.state = DhcpState::Discovering;
        self.lease = DhcpLease::default();
        self.offered_ip = [0; 4];
        self.offered_server = [0; 4];
        self.last_tx_ms = None;
        self.lease_secs = 0;
        self.bound_at_ms = 0;
        self.attempts = 0;
    }

    /// Returns `true` if a dynamic DHCP lease has reached its expiration time.
    #[inline]
    pub const fn is_lease_expired(&self, now_ms: u64) -> bool {
        if !self.is_bound() || self.lease_secs == 0 {
            return false;
        }
        now_ms.saturating_sub(self.bound_at_ms) >= (self.lease_secs as u64) * 1000
    }

    #[inline]
    pub const fn is_bound(&self) -> bool {
        matches!(self.state, DhcpState::Bound)
    }

    /// Builds the next outbound DHCP Discover/Request frame if a retry timer has elapsed.
    pub fn poll_tx(
        &mut self,
        mac: [u8; 6],
        now_ms: u64,
        ip_id: u16,
        out: &mut [u8],
    ) -> Option<usize> {
        let retry_ms = 1000u64;
        if let Some(prev) = self.last_tx_ms {
            if now_ms.saturating_sub(prev) < retry_ms {
                return None;
            }
        }
        match self.state {
            DhcpState::Discovering => {
                self.last_tx_ms = Some(now_ms);
                self.attempts = self.attempts.saturating_add(1);
                self.encode_message(mac, MSG_DISCOVER, None, None, ip_id, out)
            }
            DhcpState::Requesting => {
                if self.attempts >= 5 {
                    self.state = DhcpState::Discovering;
                    self.attempts = 0;
                    self.last_tx_ms = None;
                    return None;
                }
                self.last_tx_ms = Some(now_ms);
                self.attempts = self.attempts.saturating_add(1);
                self.encode_message(
                    mac,
                    MSG_REQUEST,
                    Some(self.offered_ip),
                    Some(self.offered_server),
                    ip_id,
                    out,
                )
            }
            DhcpState::Idle | DhcpState::Bound => None,
        }
    }

    /// Processes an incoming UDP payload destined for port 68 (`BOOTREPLY`).
    /// Returns `true` when an immediate follow-up TX (e.g. `DHCP Request`) should be sent.
    pub fn on_udp_payload(&mut self, udp_payload: &[u8], src_ip: [u8; 4], now_ms: u64) -> bool {
        if udp_payload.len() < 241 || udp_payload[0] != 2 {
            return false;
        }
        let xid = u32::from_be_bytes([
            udp_payload[4],
            udp_payload[5],
            udp_payload[6],
            udp_payload[7],
        ]);
        if xid != self.xid || udp_payload[236..240] != DHCP_COOKIE {
            return false;
        }
        // RFC 2131 §4.3.1: verify hardware type/length and client MAC address (chaddr).
        if self.mac != [0; 6]
            && (udp_payload[1] != 1 || udp_payload[2] != 6 || udp_payload[28..34] != self.mac)
        {
            return false;
        }
        let yiaddr = [
            udp_payload[16],
            udp_payload[17],
            udp_payload[18],
            udp_payload[19],
        ];
        if ipv4_eq(yiaddr, [0; 4]) || ipv4_eq(yiaddr, [255, 255, 255, 255]) {
            return false;
        }

        let mut msg_type = 0u8;
        let mut netmask = [255, 255, 255, 0];
        let mut gateway = [0; 4];
        let mut dns = [[0; 4]; 2];
        let mut server_id = src_ip;
        let mut lease_secs = 0u32;

        let mut i = 240usize;
        while i < udp_payload.len() {
            let opt = udp_payload[i];
            if opt == 0 {
                i += 1;
                continue;
            }
            if opt == 255 {
                break;
            }
            if i + 1 >= udp_payload.len() {
                break;
            }
            let len = usize::from(udp_payload[i + 1]);
            let val_start = i + 2;
            let val_end = val_start + len;
            if val_end > udp_payload.len() {
                break;
            }
            let val = &udp_payload[val_start..val_end];
            match opt {
                53 if len >= 1 => msg_type = val[0],
                1 if len >= 4 => netmask.copy_from_slice(&val[0..4]),
                3 if len >= 4 => gateway.copy_from_slice(&val[0..4]),
                6 => {
                    if len >= 4 {
                        dns[0].copy_from_slice(&val[0..4]);
                    }
                    if len >= 8 {
                        dns[1].copy_from_slice(&val[4..8]);
                    }
                }
                51 if len >= 4 => {
                    lease_secs = u32::from_be_bytes([val[0], val[1], val[2], val[3]]);
                }
                54 if len >= 4 => server_id.copy_from_slice(&val[0..4]),
                _ => {}
            }
            i = val_end;
        }

        match (self.state, msg_type) {
            (DhcpState::Discovering, MSG_OFFER) => {
                if ipv4_eq(server_id, [0; 4]) {
                    return false;
                }
                self.offered_ip = yiaddr;
                self.offered_server = server_id;
                self.state = DhcpState::Requesting;
                self.attempts = 0;
                self.last_tx_ms = None;
                true
            }
            (DhcpState::Requesting, MSG_ACK) => {
                if !ipv4_eq(self.offered_server, [0; 4])
                    && !ipv4_eq(server_id, [0; 4])
                    && !ipv4_eq(server_id, self.offered_server)
                {
                    return false;
                }
                if ipv4_eq(gateway, [0; 4]) {
                    gateway = server_id;
                }
                self.lease = DhcpLease {
                    ip: yiaddr,
                    netmask,
                    gateway,
                    dns,
                    server_id,
                };
                self.lease_secs = lease_secs;
                self.bound_at_ms = now_ms;
                self.state = DhcpState::Bound;
                false
            }
            (DhcpState::Requesting, MSG_NAK) => {
                if !ipv4_eq(self.offered_server, [0; 4])
                    && !ipv4_eq(server_id, [0; 4])
                    && !ipv4_eq(server_id, self.offered_server)
                {
                    return false;
                }
                self.state = DhcpState::Discovering;
                self.attempts = 0;
                self.last_tx_ms = None;
                true
            }
            _ => false,
        }
    }

    fn encode_message(
        &self,
        mac: [u8; 6],
        msg_type: u8,
        req_ip: Option<[u8; 4]>,
        server_id: Option<[u8; 4]>,
        ip_id: u16,
        out: &mut [u8],
    ) -> Option<usize> {
        let mut bootp = [0u8; BOOTP_LEN];
        bootp[0] = 1; // BOOTREQUEST
        bootp[1] = 1; // Ethernet
        bootp[2] = 6; // MAC length
        bootp[4..8].copy_from_slice(&self.xid.to_be_bytes());
        bootp[10..12].copy_from_slice(&0x8000u16.to_be_bytes()); // Broadcast flag
        bootp[28..34].copy_from_slice(&mac);
        bootp[236..240].copy_from_slice(&DHCP_COOKIE);

        let mut p = 240usize;
        // Option 53: DHCP Message Type
        bootp[p..p + 3].copy_from_slice(&[53, 1, msg_type]);
        p += 3;
        // Option 61: Client Identifier
        bootp[p..p + 3].copy_from_slice(&[61, 7, 1]);
        bootp[p + 3..p + 9].copy_from_slice(&mac);
        p += 9;
        // Option 50: Requested IP Address (for DHCP Request)
        if let Some(ip) = req_ip {
            bootp[p..p + 2].copy_from_slice(&[50, 4]);
            bootp[p + 2..p + 6].copy_from_slice(&ip);
            p += 6;
        }
        // Option 54: Server Identifier (for DHCP Request)
        if let Some(srv) = server_id {
            if srv != [0; 4] {
                bootp[p..p + 2].copy_from_slice(&[54, 4]);
                bootp[p + 2..p + 6].copy_from_slice(&srv);
                p += 6;
            }
        }
        // Option 55: Parameter Request List (Subnet, Router, DNS)
        bootp[p..p + 5].copy_from_slice(&[55, 3, 1, 3, 6]);
        p += 5;
        // Option 255: End
        bootp[p] = 255;

        build_udp_frame(
            out,
            BROADCAST_MAC,
            mac,
            [0, 0, 0, 0],
            [255, 255, 255, 255],
            DHCP_CLIENT_PORT,
            DHCP_SERVER_PORT,
            ip_id,
            &bootp,
        )
    }
}

impl Default for DhcpClient {
    fn default() -> Self {
        Self::new()
    }
}
