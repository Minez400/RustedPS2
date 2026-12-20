//! Unified HTTP/1.1 + native TLS 1.3 (`https://`) client with DNS LRU cache, session cookies,
//! redirects (`final_url`), chunked transfer, and streaming gzip decompression.

use ps2_io::http::{
    for_each_set_cookie, format_http_request_ex, parse_http_response, parse_url,
    resolve_relative_url, HttpError, HttpMethod,
};
use ps2_io::net::SocketAddrV4;
use ps2_tls::{TlsConfig, TlsRng, TlsStream};

use crate::net::TcpSocket;
use crate::net_transport::{
    exchange_over_transport, last_http_diag, map_tls_err, set_http_diag, with_net_state,
};
pub use crate::net_transport::{
    clear_http_caches, resolve_cached, set_tls_verify_mode, tls_verify_mode,
};

/// High-level ergonomic HTTP/1.1 + HTTPS (TLS 1.3) client (`Http::get`, `Http::post`, `Http::head`).
pub struct Http;

/// Owned-buffer result metadata returned by [`Http::get`] / [`Http::request`].
#[derive(Clone, Copy, Debug)]
pub struct HttpResult<'a> {
    pub status: u16,
    pub content_type: &'a str,
    pub body: &'a [u8],
    pub final_url: [u8; 256],
    pub final_url_len: usize,
    pub is_https: bool,
}

impl HttpResult<'_> {
    #[inline]
    pub fn final_url_str(&self) -> &str {
        core::str::from_utf8(&self.final_url[..self.final_url_len]).unwrap_or("")
    }
}

impl Http {
    /// Returns a short diagnostic tag for the most recent HTTP error (e.g. `"empty_eof_0B"`, `"gzip_crc"`).
    #[inline]
    pub fn last_error_diag() -> &'static str {
        last_http_diag()
    }

    /// Performs an HTTP/1.1 or HTTPS (TLS 1.3) `GET` request (DNS cache, up to 5 redirects, chunked & gzip).
    pub fn get<'a>(url: &str, buf: &'a mut [u8]) -> Result<HttpResult<'a>, HttpError> {
        Self::request_inner(HttpMethod::Get, url, None, buf, false).map(|(r, _)| r)
    }

    /// Performs an HTTP/HTTPS `GET` request that gracefully truncates oversized bodies instead of
    /// returning `BufferTooSmall`. Returns `(HttpResult, was_truncated)`.
    pub fn get_truncated<'a>(
        url: &str,
        buf: &'a mut [u8],
    ) -> Result<(HttpResult<'a>, bool), HttpError> {
        Self::request_inner(HttpMethod::Get, url, None, buf, true)
    }

    /// Performs an HTTP/HTTPS `POST` request with an optional payload.
    pub fn post<'a>(
        url: &str,
        body: &[u8],
        buf: &'a mut [u8],
    ) -> Result<HttpResult<'a>, HttpError> {
        Self::request_inner(HttpMethod::Post, url, Some(body), buf, false).map(|(r, _)| r)
    }

    /// Performs an HTTP/HTTPS `POST` request that gracefully truncates oversized bodies.
    pub fn post_truncated<'a>(
        url: &str,
        body: &[u8],
        buf: &'a mut [u8],
    ) -> Result<(HttpResult<'a>, bool), HttpError> {
        Self::request_inner(HttpMethod::Post, url, Some(body), buf, true)
    }

    /// Performs an HTTP/HTTPS request (`GET`, `POST`, or `HEAD`) writing the response into `buf`.
    pub fn request<'a>(
        method: HttpMethod,
        initial_url: &str,
        req_body: Option<&[u8]>,
        buf: &'a mut [u8],
    ) -> Result<HttpResult<'a>, HttpError> {
        Self::request_inner(method, initial_url, req_body, buf, false).map(|(r, _)| r)
    }

    fn request_inner<'a>(
        method: HttpMethod,
        initial_url: &str,
        req_body: Option<&[u8]>,
        buf: &'a mut [u8],
        allow_truncate: bool,
    ) -> Result<(HttpResult<'a>, bool), HttpError> {
        let mut url_storage = [0u8; 512];
        let ubytes = initial_url.as_bytes();
        if ubytes.len() > url_storage.len() {
            return Err(HttpError::BufferTooSmall);
        }
        url_storage[..ubytes.len()].copy_from_slice(ubytes);
        let mut cur_len = ubytes.len();
        let mut cur_method = method;
        let mut cur_body = req_body;

        for _ in 0..=5 {
            let cur_url =
                core::str::from_utf8(&url_storage[..cur_len]).map_err(|_| HttpError::InvalidUrl)?;
            let parsed = parse_url(cur_url)?;
            let is_https = parsed.is_https();
            let ip = resolve_cached(parsed.host)?;
            let tcp = match TcpSocket::connect(SocketAddrV4::new(ip, parsed.port)) {
                Ok(s) => s,
                Err(e) => {
                    with_net_state(|st| st.dns_cache.remove(parsed.host));
                    return Err(HttpError::Network(e));
                }
            };

            let mut cookie_hdr = [0u8; 512];
            let cookie_len = with_net_state(|st| {
                st.cookies
                    .format_cookie_header(parsed.host, parsed.path, is_https, &mut cookie_hdr)
            });

            let mut hdr_buf = [0u8; 1280];
            let hdr_len = if let Some(b) = cur_body {
                let mut tmp_len = format_http_request_ex(
                    cur_method,
                    &parsed,
                    &cookie_hdr[..cookie_len],
                    None,
                    &mut hdr_buf,
                )?;
                tmp_len = tmp_len.saturating_sub(2);
                let mut cl_buf = [0u8; 40];
                let cl_len = format_content_length_hdr(b.len(), &mut cl_buf);
                if tmp_len + cl_len > hdr_buf.len() {
                    return Err(HttpError::BufferTooSmall);
                }
                hdr_buf[tmp_len..tmp_len + cl_len].copy_from_slice(&cl_buf[..cl_len]);
                tmp_len + cl_len
            } else {
                format_http_request_ex(
                    cur_method,
                    &parsed,
                    &cookie_hdr[..cookie_len],
                    None,
                    &mut hdr_buf,
                )?
            };

            let (got, mut truncated) = if is_https {
                with_net_state(|st| {
                    let rng = st.rng.get_or_insert_with(TlsRng::from_hardware_entropy);
                    rng.mix_entropy(parsed.host.as_bytes());
                    let cfg = TlsConfig {
                        server_name: parsed.host,
                        alpn: &[b"http/1.1"],
                        verify: st.tls_verify,
                    };
                    let tls = TlsStream::connect(tcp, cfg, rng, &mut st.tls_bufs)
                        .map_err(map_tls_err)?;
                    exchange_over_transport(
                        tls,
                        &hdr_buf[..hdr_len],
                        cur_body,
                        cur_method,
                        buf,
                        allow_truncate,
                    )
                })?
            } else {
                exchange_over_transport(
                    tcp,
                    &hdr_buf[..hdr_len],
                    cur_body,
                    cur_method,
                    buf,
                    allow_truncate,
                )?
            };

            let mut resp_start = 0usize;
            let (status, is_redirect, loc_copy, loc_len, body_off, chunked, gzipped, deflated) = loop {
                let resp = parse_http_response(&buf[resp_start..got])
                    .inspect_err(|_| set_http_diag("hdr_parse"))?;
                let abs_body_off = resp_start + resp.body_offset;
                if (100..200).contains(&resp.status) && abs_body_off < got {
                    resp_start = abs_body_off;
                    continue;
                }
                with_net_state(|st| {
                    for_each_set_cookie(&buf[resp_start..abs_body_off], |cookie_val| {
                        st.cookies.store_set_cookie_at(
                            parsed.host,
                            parsed.path,
                            cookie_val,
                            parsed.is_https(),
                            None,
                        );
                    });
                });
                let mut lb = [0u8; 512];
                let mut ll = 0usize;
                let redir = matches!(resp.status, 301 | 302 | 303 | 307 | 308);
                if redir {
                    if let Some(loc) = resp.location {
                        if let Some(resolved) = resolve_relative_url(cur_url, loc, &mut lb) {
                            ll = resolved.len();
                        }
                    }
                }
                break (
                    resp.status,
                    redir,
                    lb,
                    ll,
                    abs_body_off,
                    resp.chunked,
                    resp.gzipped,
                    resp.deflated,
                );
            };

            if is_redirect && loc_len > 0 {
                url_storage[..loc_len].copy_from_slice(&loc_copy[..loc_len]);
                cur_len = loc_len;
                if status == 303 || (cur_method == HttpMethod::Post && matches!(status, 301 | 302)) {
                    cur_method = HttpMethod::Get;
                    cur_body = None;
                }
                continue;
            }

            let no_body = cur_method == HttpMethod::Head || matches!(status, 204 | 304);
            let mut body_len = if no_body { 0 } else { got.saturating_sub(body_off) };
            if chunked && !no_body {
                let (decoded, finished) = ps2_io::http::decode_chunked_partial_in_place(
                    buf,
                    body_off,
                    body_len,
                    truncated,
                )
                .inspect_err(|_| set_http_diag("chunked_decode"))?;
                body_len = decoded;
                if !finished {
                    truncated = true;
                }
            }
            if (gzipped || deflated) && body_len > 0 {
                if truncated {
                    // Never return raw compressed bytes as if they were decompressed text/data.
                    return Err(HttpError::BufferTooSmall);
                }
                let tail_start = body_off + body_len;
                let (head, tail) = buf.split_at_mut(tail_start);
                if tail.is_empty() {
                    return Err(HttpError::BufferTooSmall);
                }
                let src = &head[body_off..tail_start];
                if gzipped {
                    if allow_truncate {
                        let (inflated, gz_trunc) = ps2_io::deflate::inflate_gzip_partial(src, tail)
                            .map_err(|e| {
                                set_http_diag(match e {
                                    ps2_io::deflate::DeflateError::TruncatedInput => "gzip_trunc",
                                    ps2_io::deflate::DeflateError::InvalidHeader => "gzip_hdr",
                                    ps2_io::deflate::DeflateError::InvalidBlockType => "gzip_btype",
                                    ps2_io::deflate::DeflateError::InvalidHuffmanTree => "gzip_huff",
                                    ps2_io::deflate::DeflateError::InvalidDistance => "gzip_dist",
                                    ps2_io::deflate::DeflateError::OutputTooSmall => "gzip_oom",
                                    ps2_io::deflate::DeflateError::ChecksumMismatch => "gzip_crc",
                                });
                                HttpError::InvalidResponse
                            })?;
                        buf.copy_within(tail_start..tail_start + inflated, body_off);
                        body_len = inflated;
                        if gz_trunc {
                            truncated = true;
                        }
                    } else {
                        let inflated =
                            ps2_io::deflate::inflate_gzip(src, tail).map_err(|e| match e {
                                ps2_io::deflate::DeflateError::OutputTooSmall => {
                                    HttpError::BufferTooSmall
                                }
                                _ => {
                                    set_http_diag("gzip_strict");
                                    HttpError::InvalidResponse
                                }
                            })?;
                        buf.copy_within(tail_start..tail_start + inflated, body_off);
                        body_len = inflated;
                    }
                } else {
                    // RFC 9110 `Content-Encoding: deflate` is ZLIB (RFC 1950); fall back to raw DEFLATE.
                    let inflated = ps2_io::deflate::inflate_zlib(src, tail)
                        .or_else(|_| ps2_io::deflate::inflate_raw(src, tail))
                        .map_err(|e| match e {
                            ps2_io::deflate::DeflateError::OutputTooSmall => {
                                HttpError::BufferTooSmall
                            }
                            _ => {
                                set_http_diag("deflate_err");
                                HttpError::InvalidResponse
                            }
                        })?;
                    buf.copy_within(tail_start..tail_start + inflated, body_off);
                    body_len = inflated;
                }
            }
            let resp = parse_http_response(&buf[resp_start..body_off + body_len])
                .inspect_err(|_| set_http_diag("post_parse"))?;
            let mut final_url = [0u8; 256];
            let mut final_url_len = cur_len.min(final_url.len());
            while final_url_len > 0 && !cur_url.is_char_boundary(final_url_len) {
                final_url_len -= 1;
            }
            final_url[..final_url_len].copy_from_slice(&url_storage[..final_url_len]);
            return Ok((
                HttpResult {
                    status,
                    content_type: resp.content_type,
                    body: &buf[body_off..body_off + body_len],
                    final_url,
                    final_url_len,
                    is_https,
                },
                truncated,
            ));
        }

        Err(HttpError::TooManyRedirects)
    }
}

fn format_content_length_hdr(len: usize, out: &mut [u8; 40]) -> usize {
    use core::fmt::Write;
    struct FixedW<'a>(&'a mut [u8], &'a mut usize);
    impl Write for FixedW<'_> {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            let b = s.as_bytes();
            let n = b.len().min(self.0.len() - *self.1);
            self.0[*self.1..*self.1 + n].copy_from_slice(&b[..n]);
            *self.1 += n;
            Ok(())
        }
    }
    let mut pos = 0usize;
    let _ = write!(FixedW(out, &mut pos), "Content-Length: {len}\r\n\r\n");
    pos
}
