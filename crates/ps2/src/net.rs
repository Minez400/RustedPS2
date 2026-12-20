//! High-level PlayStation 2 TCP/UDP/TLS 1.3/HTTP(S) socket facade backed by `PS2IPS` (`ps2::net`).

pub use ps2_io::cookies::CookieJar;
pub use ps2_io::dns::{decode_dns_response, encode_dns_query, resolve_host as resolve};
pub use ps2_io::dns_cache::DnsCache;
pub use ps2_io::http::{
    decode_chunked_in_place, format_http_request, parse_http_response, parse_url,
    resolve_relative_url, HttpError, HttpMethod, HttpResponse, ParsedUrl,
};
pub use ps2_io::json;
pub use ps2_io::net::{
    IpConfig, Ipv4Addr, NetError, NetIrxBundle, SockAddrIn, SocketAddrV4, SocketKind,
};
pub use ps2_tls::TlsVerifyMode;

pub use crate::net_http::{
    clear_http_caches, resolve_cached, set_tls_verify_mode, tls_verify_mode, Http, HttpResult,
};

/// Initializes the PS2 `PS2IPS` network stack, loads bundled IRX drivers, and requests DHCP on `sm0`
/// (blocking up to 4.5s for an IPv4 lease).
pub fn init_with_bundle(bundle: &NetIrxBundle<'_>) -> Result<IpConfig, NetError> {
    #[cfg(target_arch = "mips")]
    {
        ps2_io::net::hw::load_net_irx_and_init(bundle)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = bundle;
        Err(NetError::NotInitialized)
    }
}

/// Loads bundled network IRX drivers and starts DHCP on `sm0` **without blocking** (poll [`ip_config`] per frame).
pub fn start_with_bundle(bundle: &NetIrxBundle<'_>) -> Result<IpConfig, NetError> {
    #[cfg(target_arch = "mips")]
    {
        ps2_io::net::hw::start_net_irx_dhcp(bundle)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = bundle;
        Err(NetError::NotInitialized)
    }
}

/// Waits up to `timeout_ms` for `sm0` to acquire a DHCP lease.
pub fn wait_dhcp(timeout_ms: u32) -> Result<IpConfig, NetError> {
    #[cfg(target_arch = "mips")]
    {
        ps2_io::net::hw::wait_for_dhcp(timeout_ms)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = timeout_ms;
        Err(NetError::NotInitialized)
    }
}

/// Reads the current `sm0` IPv4 configuration (IP, netmask, gateway, DHCP status, MAC).
pub fn ip_config() -> Option<IpConfig> {
    #[cfg(target_arch = "mips")]
    {
        ps2_io::net::hw::ps2ips_getconfig("sm0").ok()
    }
    #[cfg(not(target_arch = "mips"))]
    {
        None
    }
}

/// RAII TCP stream socket (`AF_INET`, `SOCK_STREAM`).
pub struct TcpSocket {
    fd: i32,
}

impl TcpSocket {
    pub fn connect(addr: SocketAddrV4) -> Result<Self, NetError> {
        #[cfg(target_arch = "mips")]
        {
            let fd = ps2_io::net::hw::ps2ips_socket(SocketKind::TcpStream)?;
            if let Err(e) = ps2_io::net::hw::ps2ips_connect(fd, addr) {
                ps2_io::net::hw::ps2ips_disconnect(fd);
                return Err(e);
            }
            Ok(Self { fd })
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = addr;
            Err(NetError::NotInitialized)
        }
    }

    #[inline]
    pub const fn raw_fd(&self) -> i32 {
        self.fd
    }

    pub fn send(&mut self, data: &[u8]) -> Result<usize, NetError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::net::hw::ps2ips_send(self.fd, data)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = data;
            Err(NetError::NotInitialized)
        }
    }

    pub fn recv(&mut self, dst: &mut [u8]) -> Result<usize, NetError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::net::hw::ps2ips_recv(self.fd, dst)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = dst;
            Err(NetError::NotInitialized)
        }
    }

    pub fn recv_timeout(&mut self, dst: &mut [u8], timeout_ms: u32) -> Result<usize, NetError> {
        #[cfg(target_arch = "mips")]
        {
            if !ps2_io::net::hw::ps2ips_select_read(self.fd, timeout_ms)? {
                return Err(NetError::Timeout);
            }
            ps2_io::net::hw::ps2ips_recv(self.fd, dst)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (dst, timeout_ms);
            Err(NetError::NotInitialized)
        }
    }
}

impl Drop for TcpSocket {
    fn drop(&mut self) {
        #[cfg(target_arch = "mips")]
        ps2_io::net::hw::ps2ips_disconnect(self.fd);
    }
}

/// RAII UDP datagram socket (`AF_INET`, `SOCK_DGRAM`).
pub struct UdpSocket {
    fd: i32,
}

impl UdpSocket {
    pub fn bind(local: SocketAddrV4) -> Result<Self, NetError> {
        #[cfg(target_arch = "mips")]
        {
            let fd = ps2_io::net::hw::ps2ips_socket(SocketKind::UdpDatagram)?;
            if let Err(e) = ps2_io::net::hw::ps2ips_bind(fd, local) {
                ps2_io::net::hw::ps2ips_disconnect(fd);
                return Err(e);
            }
            Ok(Self { fd })
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = local;
            Err(NetError::NotInitialized)
        }
    }

    #[inline]
    pub const fn raw_fd(&self) -> i32 {
        self.fd
    }

    /// Sends a UDP datagram to `remote` (associates peer address on the datagram socket).
    pub fn send_to(&mut self, data: &[u8], remote: SocketAddrV4) -> Result<usize, NetError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::net::hw::ps2ips_connect(self.fd, remote)?;
            ps2_io::net::hw::ps2ips_send(self.fd, data)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (data, remote);
            Err(NetError::NotInitialized)
        }
    }

    pub fn recv(&mut self, dst: &mut [u8]) -> Result<usize, NetError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::net::hw::ps2ips_recv(self.fd, dst)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = dst;
            Err(NetError::NotInitialized)
        }
    }

    pub fn recv_timeout(&mut self, dst: &mut [u8], timeout_ms: u32) -> Result<usize, NetError> {
        #[cfg(target_arch = "mips")]
        {
            if !ps2_io::net::hw::ps2ips_select_read(self.fd, timeout_ms)? {
                return Err(NetError::Timeout);
            }
            ps2_io::net::hw::ps2ips_recv(self.fd, dst)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (dst, timeout_ms);
            Err(NetError::NotInitialized)
        }
    }
}

impl Drop for UdpSocket {
    fn drop(&mut self) {
        #[cfg(target_arch = "mips")]
        ps2_io::net::hw::ps2ips_disconnect(self.fd);
    }
}
