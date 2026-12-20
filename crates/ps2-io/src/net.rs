//! PlayStation 2 IOP TCP/IP stack client (`PS2IPS`, SIFRPC ID `0x0B01_25F2`).
//! Packet layouts and RPC opcodes match `ps2sdk/common/include/ps2ip_rpc.h` and `ee/rpc/tcpips/src/ps2ipc.c`.

pub const PS2IP_IRX_ID: u32 = 0x0B01_25F2;
pub const AF_INET: u8 = 2;

/// Maximum safe single-RPC payload for `PS2IPS` `send`/`recv` (`896` bytes).
///
/// In the bundled `ps2ips.irx`, `lwip_buffer` resides at `.bss + 0x0CC0` and `rpc_buffer`
/// (`s_recv_pkt`, holding `ee_addr` and `intr_data`) immediately follows at `0x10E0` (`1056` B gap).
/// Because `do_recv`/`do_send` add up to `64` B of alignment lead (`0x0D00`) before clamping to `1024`,
/// any transfer `> 992` B overwrites `s_recv_pkt` and triggers EE `DMAC(15)` BUSERR.
/// Capping at `896` B (`0x0D00 + 896 = 0x1080 < 0x10E0`) keeps `96` B of headroom at all alignments.
pub const PS2IPS_MAX_IO_CHUNK: usize = 896;

#[inline]
pub const fn ps2ips_clamp_io_len(len: usize) -> usize {
    if len > PS2IPS_MAX_IO_CHUNK {
        PS2IPS_MAX_IO_CHUNK
    } else {
        len
    }
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ps2IpsFn {
    Accept = 1,
    Bind = 2,
    Disconnect = 3,
    Connect = 4,
    Listen = 5,
    Recv = 6,
    RecvFrom = 7,
    Send = 8,
    SendTo = 9,
    Socket = 10,
    SetConfig = 11,
    GetConfig = 12,
    Select = 13,
    Ioctl = 14,
    GetSockName = 15,
    GetPeerName = 16,
    GetSockOpt = 17,
    SetSockOpt = 18,
    GetHostByName = 19,
    DnsSetServer = 20,
    DnsGetServer = 21,
    QueryCaps = 22,
    FastSend = 23,
    FastRecv = 24,
}

/// Maximum single-RPC payload supported by RustedPS2's native pure-Rust `rps2-ips.irx`.
pub const RPS2_IPS_FAST_MAX: usize = 4096;

/// Capability reply returned by `rps2-ips.irx` on [`Ps2IpsFn::QueryCaps`] (`16` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rps2IpsCaps {
    pub magic: u32,
    pub max_burst: u32,
    pub version_bcd: u16,
    pub flags: u16,
    pub reserved: u32,
}

/// 16-byte header preceding inline 4 KB burst payloads in `rps2-ips.irx` (`FastSend` / `FastRecv`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FastIoHdr {
    pub socket_or_res: i32,
    pub len: i32,
    pub flags: u32,
    pub reserved: u32,
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SocketKind {
    TcpStream = 1,
    UdpDatagram = 2,
}

impl SocketKind {
    #[inline]
    pub const fn sock_type(self) -> i32 {
        self as i32
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetError {
    NotInitialized,
    BindFailed,
    InvalidAddress,
    SocketFailed,
    ConnectFailed,
    DnsFailed,
    Timeout,
    IoFailed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ipv4Addr(pub [u8; 4]);

impl Ipv4Addr {
    pub const UNSPECIFIED: Self = Self([0, 0, 0, 0]);
    pub const LOCALHOST: Self = Self([127, 0, 0, 1]);

    pub const fn new(a: u8, b: u8, c: u8, d: u8) -> Self {
        Self([a, b, c, d])
    }

    pub fn parse(s: &str) -> Result<Self, NetError> {
        let mut octets = [0u8; 4];
        let mut idx = 0usize;
        for part in s.split('.') {
            if idx >= 4 || part.is_empty() {
                return Err(NetError::InvalidAddress);
            }
            let val: u8 = part.parse().map_err(|_| NetError::InvalidAddress)?;
            octets[idx] = val;
            idx += 1;
        }
        if idx != 4 {
            return Err(NetError::InvalidAddress);
        }
        Ok(Self(octets))
    }

    #[inline]
    pub const fn octets(self) -> [u8; 4] {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SocketAddrV4 {
    pub ip: Ipv4Addr,
    pub port: u16,
}

impl SocketAddrV4 {
    #[inline]
    pub const fn new(ip: Ipv4Addr, port: u16) -> Self {
        Self { ip, port }
    }

    #[inline]
    pub const fn to_raw(self) -> SockAddrIn {
        SockAddrIn {
            sin_len: 16,
            sin_family: AF_INET,
            sin_port: self.port.to_be(),
            sin_addr: self.ip.0,
            sin_zero: [0; 8],
        }
    }
}

/// lwIP / PS2SDK `struct sockaddr_in` (`16` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SockAddrIn {
    pub sin_len: u8,
    pub sin_family: u8,
    pub sin_port: u16,
    pub sin_addr: [u8; 4],
    pub sin_zero: [u8; 8],
}

/// `socket_pkt` (`12` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SocketPkt {
    pub domain: i32,
    pub sock_type: i32,
    pub protocol: i32,
}

/// `listen_pkt` (`8` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ListenPkt {
    pub s: i32,
    pub backlog: i32,
}

/// `cmd_pkt` (`24` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CmdPkt {
    pub socket: i32,
    pub sockaddr: SockAddrIn,
    pub len: i32,
}

/// `s_recv_pkt` (`20` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RecvPkt {
    pub socket: i32,
    pub length: i32,
    pub flags: i32,
    pub ee_addr: u32,
    pub intr_data: u32,
}

/// `send_pkt` (`100` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SendPkt {
    pub socket: i32,
    pub length: i32,
    pub flags: i32,
    pub ee_addr: u32,
    pub sockaddr: SockAddrIn,
    pub malign: i32,
    pub malign_buff: [u8; 64],
}

impl Default for SendPkt {
    fn default() -> Self {
        Self {
            socket: 0,
            length: 0,
            flags: 0,
            ee_addr: 0,
            sockaddr: SockAddrIn::default(),
            malign: 0,
            malign_buff: [0; 64],
        }
    }
}

/// `rests_pkt` (`144` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RestsPkt {
    pub ssize: i32,
    pub esize: i32,
    pub sbuf: u32,
    pub ebuf: u32,
    pub sbuffer: [u8; 64],
    pub ebuffer: [u8; 64],
}

impl Default for RestsPkt {
    fn default() -> Self {
        Self {
            ssize: 0,
            esize: 0,
            sbuf: 0,
            ebuf: 0,
            sbuffer: [0; 64],
            ebuffer: [0; 64],
        }
    }
}

/// `gethostbyname_res_pkt` (`12` bytes, matching `ps2ip_rpc.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GetHostByNameResPkt {
    pub result: i32,
    pub h_addrtype: i16,
    pub h_length: i16,
    pub h_addr: [u8; 4],
}

/// `select_pkt` (`36` bytes, matching `ps2sdk/common/include/ps2ip_rpc.h` with `MEMP_NUM_NETCONN = 9`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelectPkt {
    pub maxfdp1_or_result: i32,
    pub timeout_p: u32,
    pub timeout_sec: i32,
    pub timeout_usec: i32,
    pub readset_p: u32,
    pub writeset_p: u32,
    pub exceptset_p: u32,
    pub readset: [u8; 2],
    pub writeset: [u8; 2],
    pub exceptset: [u8; 2],
    pub _pad: [u8; 2],
}

/// `dns_getserver_res_pkt` (`4` bytes, matching `ps2ip_rpc.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DnsGetServerResPkt {
    pub dns_server: [u8; 4],
}

/// Network interface configuration (`t_ip_info` in `ps2sdk/common/include/tcpip.h`, 32 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IpConfig {
    pub netif_name: [u8; 4],
    pub ip: [u8; 4],
    pub netmask: [u8; 4],
    pub gw: [u8; 4],
    pub dhcp_enabled: u32,
    pub dhcp_status: u32,
    pub hw_addr: [u8; 8],
}

impl IpConfig {
    pub const DHCP_STATE_BOUND: u32 = 10;

    pub const fn dhcp_sm0() -> Self {
        Self {
            netif_name: *b"sm0\0",
            ip: [0, 0, 0, 0],
            netmask: [0, 0, 0, 0],
            gw: [0, 0, 0, 0],
            dhcp_enabled: 1,
            dhcp_status: 0,
            hw_addr: [0; 8],
        }
    }

    #[inline]
    pub const fn has_ip(&self) -> bool {
        (self.ip[0] | self.ip[1] | self.ip[2] | self.ip[3]) != 0
    }

    /// Returns `true` when `sm0` has a usable IPv4 lease (DHCP bound or static IP active).
    #[inline]
    pub const fn is_ready(&self) -> bool {
        self.has_ip() && (self.dhcp_enabled == 0 || self.dhcp_status == Self::DHCP_STATE_BOUND)
    }
}

/// Optional embedded PS2 network IRX modules (`rps2-dev9` + `rps2-smap` native stack, or
/// legacy fallback modules) generated at compile time by `ps2::embed_net_irx!` / `ps2::embed_native_net_irx!`.
#[derive(Clone, Copy, Default)]
pub struct NetIrxBundle<'a> {
    pub rps2_dev9: Option<&'a [u8]>,
    pub rps2_smap: Option<&'a [u8]>,
    pub ps2dev9: Option<&'a [u8]>,
    pub netman: Option<&'a [u8]>,
    pub smap: Option<&'a [u8]>,
    pub ps2ip: Option<&'a [u8]>,
    pub ps2ips: Option<&'a [u8]>,
}

impl<'a> NetIrxBundle<'a> {
    pub const EMPTY: Self = Self {
        rps2_dev9: None,
        rps2_smap: None,
        ps2dev9: None,
        netman: None,
        smap: None,
        ps2ip: None,
        ps2ips: None,
    };

    /// Returns `true` when RustedPS2's native pure-Rust `rps2-dev9.irx` + `rps2-smap.irx` are both present.
    pub const fn has_native_stack(&self) -> bool {
        self.rps2_dev9.is_some() && self.rps2_smap.is_some()
    }

    pub const fn has_any(&self) -> bool {
        self.rps2_dev9.is_some()
            || self.rps2_smap.is_some()
            || self.ps2dev9.is_some()
            || self.netman.is_some()
            || self.smap.is_some()
            || self.ps2ip.is_some()
            || self.ps2ips.is_some()
    }
}

#[cfg(target_arch = "mips")]
#[path = "net_native_hw.rs"]
pub(crate) mod native_hw;

#[cfg(target_arch = "mips")]
#[path = "net_hw.rs"]
pub mod hw;
