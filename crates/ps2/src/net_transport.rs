//! Low-level HTTP/TLS transport adapters, shared DNS/cookie client state, and framing I/O.

use ps2_hal::critical::CriticalBorrowCell;
use ps2_io::cookies::CookieJar;
use ps2_io::dns::resolve_host_with_ttl;
use ps2_io::dns_cache::DnsCache;
use ps2_io::http::{parse_http_response, HttpError, HttpMethod};
use ps2_io::net::{Ipv4Addr, NetError};
use ps2_tls::{NetStream, TlsBuffers, TlsError, TlsRng, TlsStream, TlsVerifyMode};

use crate::net::TcpSocket;

pub(crate) struct NetClientState {
    pub(crate) tls_bufs: TlsBuffers,
    pub(crate) dns_cache: DnsCache<32>,
    pub(crate) cookies: CookieJar<24>,
    pub(crate) tls_verify: TlsVerifyMode,
    pub(crate) rng: Option<TlsRng>,
    pub(crate) dns_tick: u64,
}

static NET_STATE: CriticalBorrowCell<NetClientState> = CriticalBorrowCell::new(NetClientState {
    tls_bufs: TlsBuffers::new(),
    dns_cache: DnsCache::new(),
    cookies: CookieJar::new(),
    tls_verify: TlsVerifyMode::RequireHostname,
    rng: None,
    dns_tick: 1,
});

#[inline]
pub(crate) fn with_net_state<R>(f: impl FnOnce(&mut NetClientState) -> R) -> R {
    NET_STATE.with(f)
}

impl NetStream for TcpSocket {
    fn read_chunk(&mut self, dst: &mut [u8], timeout_ms: u32) -> Result<usize, TlsError> {
        self.recv_timeout(dst, timeout_ms).map_err(|e| match e {
            NetError::Timeout => TlsError::Timeout,
            _ => TlsError::Io,
        })
    }

    fn write_chunk(&mut self, src: &[u8]) -> Result<usize, TlsError> {
        self.send(src).map_err(|_| TlsError::Io)
    }
}

pub(crate) trait HttpTransport {
    fn write_all(&mut self, data: &[u8]) -> Result<(), HttpError>;
    fn recv_timeout(&mut self, dst: &mut [u8], timeout_ms: u32) -> Result<usize, HttpError>;
    fn close_clean(self);
}

impl HttpTransport for TcpSocket {
    fn write_all(&mut self, data: &[u8]) -> Result<(), HttpError> {
        let mut sent = 0usize;
        while sent < data.len() {
            let n = self.send(&data[sent..])?;
            if n == 0 {
                return Err(HttpError::Network(NetError::IoFailed));
            }
            sent += n;
        }
        Ok(())
    }

    fn recv_timeout(&mut self, dst: &mut [u8], timeout_ms: u32) -> Result<usize, HttpError> {
        TcpSocket::recv_timeout(self, dst, timeout_ms).map_err(HttpError::Network)
    }

    fn close_clean(self) {}
}

impl HttpTransport for TlsStream<'_, TcpSocket> {
    fn write_all(&mut self, data: &[u8]) -> Result<(), HttpError> {
        TlsStream::write_all(self, data).map_err(map_tls_err)
    }

    fn recv_timeout(&mut self, dst: &mut [u8], timeout_ms: u32) -> Result<usize, HttpError> {
        TlsStream::read(self, dst, timeout_ms).map_err(map_tls_err)
    }

    fn close_clean(mut self) {
        self.close_notify();
    }
}

pub(crate) fn map_tls_err(err: TlsError) -> HttpError {
    match err {
        TlsError::Timeout => HttpError::Network(NetError::Timeout),
        TlsError::Io | TlsError::UnexpectedEof => HttpError::Network(NetError::IoFailed),
        TlsError::HostnameMismatch => HttpError::TlsHostnameMismatch,
        TlsError::UnsupportedVersion => HttpError::TlsNotSupported,
        _ => HttpError::TlsHandshakeFailed,
    }
}

/// Walks RFC 9112 chunked transfer framing and returns `true` iff a complete terminating
/// `0`-length chunk (plus optional trailers and final `\r\n`) is present.
pub(crate) fn is_chunked_complete(mut data: &[u8]) -> bool {
    loop {
        let Some(crlf) = data.windows(2).position(|w| w == b"\r\n") else {
            return false;
        };
        let size_line = &data[..crlf];
        let hex_part = match size_line.iter().position(|&b| b == b';') {
            Some(idx) => &size_line[..idx],
            None => size_line,
        };
        let mut hex_start = 0usize;
        while hex_start < hex_part.len() && matches!(hex_part[hex_start], b' ' | b'\t') {
            hex_start += 1;
        }
        let mut hex_end = hex_part.len();
        while hex_end > hex_start && matches!(hex_part[hex_end - 1], b' ' | b'\t') {
            hex_end -= 1;
        }
        let hex_bytes = &hex_part[hex_start..hex_end];
        if hex_bytes.is_empty() {
            return false;
        }
        let mut chunk_size = 0usize;
        for &b in hex_bytes {
            let d = match b {
                b'0'..=b'9' => (b - b'0') as usize,
                b'a'..=b'f' => (b - b'a' + 10) as usize,
                b'A'..=b'F' => (b - b'A' + 10) as usize,
                _ => return false,
            };
            chunk_size = match chunk_size.checked_mul(16).and_then(|v| v.checked_add(d)) {
                Some(v) => v,
                None => return false,
            };
        }
        data = &data[crlf + 2..];
        if chunk_size == 0 {
            if data.starts_with(b"\r\n") {
                return true;
            }
            return data.windows(4).any(|w| w == b"\r\n\r\n");
        }
        let Some(needed) = chunk_size.checked_add(2) else {
            return false;
        };
        if data.len() < needed {
            return false;
        }
        if &data[chunk_size..needed] != b"\r\n" {
            return false;
        }
        data = &data[needed..];
    }
}

static LAST_HTTP_DIAG: ps2_hal::critical::CriticalCell<&'static str> =
    ps2_hal::critical::CriticalCell::new("");

#[inline]
pub(crate) fn set_http_diag(msg: &'static str) {
    LAST_HTTP_DIAG.set(msg);
}

#[inline]
pub(crate) fn last_http_diag() -> &'static str {
    LAST_HTTP_DIAG.get()
}

pub(crate) fn exchange_over_transport<T: HttpTransport>(
    mut conn: T,
    hdr: &[u8],
    body: Option<&[u8]>,
    method: HttpMethod,
    buf: &mut [u8],
    allow_truncate: bool,
) -> Result<(usize, bool), HttpError> {
    conn.write_all(hdr)?;
    if let Some(b) = body {
        conn.write_all(b)?;
    }

    let mut got = 0usize;
    let mut truncated = false;
    let mut peek_off = 0usize;
    let mut headers_parsed = false;
    let mut eof_reached = false;
    let mut parsed_expected_end: Option<usize> = None;
    let mut parsed_is_chunked = false;
    let mut parsed_body_off = 0usize;
    let mut chunked_done = false;

    while got < buf.len() {
        let timeout_ms = if got == 0 { 8000 } else { 2500 };
        match conn.recv_timeout(&mut buf[got..], timeout_ms) {
            Ok(0) => {
                eof_reached = true;
                break;
            }
            Ok(n) => {
                got += n;
                while !headers_parsed && peek_off < got {
                    let Ok(peek) = parse_http_response(&buf[peek_off..got]) else {
                        break;
                    };
                    let abs_body_off = peek_off + peek.body_offset;
                    if (100..200).contains(&peek.status) {
                        peek_off = abs_body_off;
                        continue;
                    }
                    headers_parsed = true;
                    parsed_body_off = abs_body_off;
                    parsed_is_chunked = peek.chunked;
                    let no_b = method == HttpMethod::Head || matches!(peek.status, 204 | 304);
                    if no_b {
                        parsed_expected_end = Some(abs_body_off);
                    } else if let Some(cl) = peek.content_length {
                        parsed_expected_end = abs_body_off.checked_add(cl);
                    }
                    break;
                }
                if let Some(exp_end) = parsed_expected_end {
                    if got >= exp_end {
                        break;
                    }
                } else if parsed_is_chunked && is_chunked_complete(&buf[parsed_body_off..got]) {
                    chunked_done = true;
                    break;
                }
            }
            Err(HttpError::Network(NetError::Timeout))
                if headers_parsed
                    && parsed_expected_end.is_none()
                    && !parsed_is_chunked
                    && got > parsed_body_off =>
            {
                // Close-delimited HTTP/1.0-style response without Content-Length/chunked where peer
                // lingered after sending the body.
                break;
            }
            Err(e) => {
                conn.close_clean();
                return Err(e);
            }
        }
    }

    if !headers_parsed {
        conn.close_clean();
        if got == buf.len() {
            set_http_diag("hdr_overflow");
            return Err(HttpError::BufferTooSmall);
        }
        set_http_diag(if got == 0 {
            "empty_eof_0B"
        } else {
            "partial_hdr_eof"
        });
        return Err(HttpError::InvalidResponse);
    }

    let framing_complete = if let Some(exp_end) = parsed_expected_end {
        got >= exp_end
    } else if parsed_is_chunked {
        chunked_done
    } else {
        eof_reached || got < buf.len()
    };

    if eof_reached && !framing_complete {
        if allow_truncate {
            truncated = true;
        } else {
            conn.close_clean();
            set_http_diag(if parsed_is_chunked {
                "chunked_eof"
            } else {
                "body_eof"
            });
            return Err(HttpError::InvalidResponse);
        }
    } else if got == buf.len() && !framing_complete {
        if allow_truncate {
            truncated = true;
        } else {
            let known_too_large = parsed_expected_end.is_some_and(|exp_end| exp_end > buf.len());
            if known_too_large {
                conn.close_clean();
                return Err(HttpError::BufferTooSmall);
            }
            let mut probe = [0u8; 1];
            if matches!(conn.recv_timeout(&mut probe, 200), Ok(n) if n > 0) {
                conn.close_clean();
                return Err(HttpError::BufferTooSmall);
            }
        }
    }
    conn.close_clean();
    Ok((got, truncated))
}

/// Resolves `host` through the in-RAM LRU DNS cache (falling back to RFC 1035 UDP DNS).
pub fn resolve_cached(host: &str) -> Result<Ipv4Addr, NetError> {
    let trimmed = host.trim();
    if let Ok(ip) = Ipv4Addr::parse(trimmed) {
        return Ok(ip);
    }
    if trimmed.eq_ignore_ascii_case("localhost") {
        return Ok(Ipv4Addr::LOCALHOST);
    }
    let uptime_s = crate::system::System::uptime_secs();
    let now = with_net_state(|st| {
        if uptime_s > 0 {
            st.dns_tick = st.dns_tick.max(uptime_s);
        } else {
            st.dns_tick = st.dns_tick.saturating_add(1);
        }
        st.dns_tick
    });
    if let Some(ip) = with_net_state(|st| st.dns_cache.lookup(trimmed, now)) {
        return Ok(ip);
    }
    let (ip, ttl) = resolve_host_with_ttl(trimmed)?;
    with_net_state(|st| {
        st.dns_cache.insert(trimmed, ip, u64::from(ttl), now);
    });
    Ok(ip)
}

/// Configures the TLS 1.3 leaf certificate verification policy used by [`crate::net_http::Http`].
pub fn set_tls_verify_mode(mode: TlsVerifyMode) {
    with_net_state(|st| st.tls_verify = mode);
}

/// Returns the active TLS 1.3 leaf certificate verification policy.
pub fn tls_verify_mode() -> TlsVerifyMode {
    with_net_state(|st| st.tls_verify)
}

/// Clears both the in-RAM DNS cache and session cookie jar.
pub fn clear_http_caches() {
    with_net_state(|st| {
        st.dns_cache.clear();
        st.cookies.clear();
    });
}
