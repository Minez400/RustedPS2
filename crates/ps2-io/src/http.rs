//! Zero-allocation `#![no_std]` HTTP/1.1 wire codec (request formatting, response parsing & chunked transfer).

use core::fmt::Write;

use crate::http_url::SliceWriter;
pub use crate::http_url::{parse_url, resolve_relative_url, ParsedUrl};
use crate::net::NetError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
    Head,
}

impl HttpMethod {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Head => "HEAD",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpError {
    InvalidUrl,
    TlsNotSupported,
    TlsHandshakeFailed,
    TlsHostnameMismatch,
    Network(NetError),
    InvalidResponse,
    BufferTooSmall,
    TooManyRedirects,
}

impl From<NetError> for HttpError {
    fn from(value: NetError) -> Self {
        Self::Network(value)
    }
}

/// Formats an HTTP/1.1 request into `out` with optional extra headers (e.g. `Cookie: ...`), returning byte length.
pub fn format_http_request_ex(
    method: HttpMethod,
    url: &ParsedUrl<'_>,
    extra_headers: &[u8],
    body: Option<&[u8]>,
    out: &mut [u8],
) -> Result<usize, HttpError> {
    let mut w = SliceWriter::new(out);
    let _ = w.as_str();
    let req_path_prefix = if url.path.starts_with('/') { "" } else { "/" };
    write!(
        w,
        "{} {req_path_prefix}{} HTTP/1.1\r\n",
        method.as_str(),
        url.path
    )
    .map_err(|_| HttpError::BufferTooSmall)?;
    if url.port == url.default_port() {
        write!(w, "Host: {}\r\n", url.host).map_err(|_| HttpError::BufferTooSmall)?;
    } else {
        write!(w, "Host: {}:{}\r\n", url.host, url.port).map_err(|_| HttpError::BufferTooSmall)?;
    }
    write!(
        w,
        "User-Agent: RustedPS2/1.0 (PlayStation 2)\r\n\
         Accept: text/html, application/xhtml+xml, text/plain, image/jpeg, image/png, image/gif, image/x-icon, image/bmp;q=0.9, */*;q=0.5\r\n\
         Accept-Encoding: gzip, deflate, identity\r\n\
         Connection: close\r\n"
    )
    .map_err(|_| HttpError::BufferTooSmall)?;
    if !extra_headers.is_empty() {
        if w.len + extra_headers.len() > w.buf.len() {
            return Err(HttpError::BufferTooSmall);
        }
        w.buf[w.len..w.len + extra_headers.len()].copy_from_slice(extra_headers);
        w.len += extra_headers.len();
    }
    if let Some(b) = body {
        let has_ct = extra_headers
            .windows(13)
            .any(|win| win.eq_ignore_ascii_case(b"content-type:"));
        if method == HttpMethod::Post && !has_ct {
            write!(w, "Content-Type: application/x-www-form-urlencoded\r\n")
                .map_err(|_| HttpError::BufferTooSmall)?;
        }
        write!(w, "Content-Length: {}\r\n\r\n", b.len()).map_err(|_| HttpError::BufferTooSmall)?;
        if w.len + b.len() > w.buf.len() {
            return Err(HttpError::BufferTooSmall);
        }
        w.buf[w.len..w.len + b.len()].copy_from_slice(b);
        w.len += b.len();
    } else if method == HttpMethod::Post {
        write!(w, "Content-Length: 0\r\n\r\n").map_err(|_| HttpError::BufferTooSmall)?;
    } else {
        write!(w, "\r\n").map_err(|_| HttpError::BufferTooSmall)?;
    }
    Ok(w.len)
}

/// Formats an HTTP/1.1 request into `out`, returning byte length.
pub fn format_http_request(
    method: HttpMethod,
    url: &ParsedUrl<'_>,
    body: Option<&[u8]>,
    out: &mut [u8],
) -> Result<usize, HttpError> {
    format_http_request_ex(method, url, b"", body, out)
}

/// Invokes `f` for every `Set-Cookie` header value inside a raw HTTP response header block.
pub fn for_each_set_cookie(raw_response: &[u8], mut f: impl FnMut(&str)) {
    let Some(body_off) = find_header_end(raw_response) else {
        return;
    };
    let header_bytes = &raw_response[..body_off - 4];
    for raw_line in header_bytes.split(|&b| b == b'\n').skip(1) {
        let trimmed = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        let Ok(line) = core::str::from_utf8(trimmed) else {
            continue;
        };
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("set-cookie") {
                f(v.trim());
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct HttpResponse<'a> {
    pub status: u16,
    pub content_type: &'a str,
    pub content_length: Option<usize>,
    pub location: Option<&'a str>,
    pub chunked: bool,
    pub gzipped: bool,
    pub deflated: bool,
    pub body_offset: usize,
    pub body: &'a [u8],
}

fn find_header_end(raw: &[u8]) -> Option<usize> {
    for i in 0..raw.len().saturating_sub(3) {
        if &raw[i..i + 4] == b"\r\n\r\n" {
            return Some(i + 4);
        }
    }
    None
}

/// Parses an HTTP/1.0 or HTTP/1.1 response header block and returns metadata + raw body slice.
pub fn parse_http_response(raw: &[u8]) -> Result<HttpResponse<'_>, HttpError> {
    let body_offset = find_header_end(raw).ok_or(HttpError::InvalidResponse)?;
    let header_bytes = &raw[..body_offset - 4];
    let mut lines = header_bytes.split(|&b| b == b'\n');
    let first = lines.next().ok_or(HttpError::InvalidResponse)?;
    let status_line = core::str::from_utf8(first.strip_suffix(b"\r").unwrap_or(first))
        .map_err(|_| HttpError::InvalidResponse)?;
    let mut parts = status_line.split_whitespace();
    let proto = parts.next().ok_or(HttpError::InvalidResponse)?;
    if !proto.starts_with("HTTP/") {
        return Err(HttpError::InvalidResponse);
    }
    let status = parts
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or(HttpError::InvalidResponse)?;

    let mut content_type = "text/plain";
    let mut content_length = None;
    let mut location = None;
    let mut chunked = false;
    let mut gzipped = false;
    let mut deflated = false;

    for raw_line in lines {
        let trimmed = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        let Ok(line) = core::str::from_utf8(trimmed) else {
            continue;
        };
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key.eq_ignore_ascii_case("content-type") {
            content_type = val;
        } else if key.eq_ignore_ascii_case("content-length") {
            if let Ok(cl) = val.parse::<usize>() {
                content_length = Some(cl);
            }
        } else if key.eq_ignore_ascii_case("location") {
            location = Some(val);
        } else if key.eq_ignore_ascii_case("transfer-encoding")
            && contains_ascii_icase(val, "chunked")
        {
            chunked = true;
        } else if key.eq_ignore_ascii_case("content-encoding") {
            if contains_ascii_icase(val, "gzip") {
                gzipped = true;
            } else if contains_ascii_icase(val, "deflate") {
                deflated = true;
            }
        }
    }

    // RFC 9112 §6.3: 1xx, 204, and 304 responses never carry a message body.
    if (100..200).contains(&status) || matches!(status, 204 | 304) {
        chunked = false;
        content_length = Some(0);
    } else if chunked {
        // RFC 9112 §6.3: Transfer-Encoding overrides Content-Length to prevent smuggling.
        content_length = None;
    }

    Ok(HttpResponse {
        status,
        content_type,
        content_length,
        location,
        chunked,
        gzipped,
        deflated,
        body_offset,
        body: &raw[body_offset..],
    })
}

fn contains_ascii_icase(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || n.len() > h.len() {
        return false;
    }
    for i in 0..=(h.len() - n.len()) {
        if h[i..i + n.len()].eq_ignore_ascii_case(n) {
            return true;
        }
    }
    false
}

/// Decodes `Transfer-Encoding: chunked` body in place inside `buf[body_start..body_start+body_len]`,
/// returning `(decoded_len, finished)`. When `allow_partial` is `true`, a truncated stream returns
/// the clean decoded prefix written so far with `finished = false` instead of failing mid-buffer.
pub fn decode_chunked_partial_in_place(
    buf: &mut [u8],
    body_start: usize,
    body_len: usize,
    allow_partial: bool,
) -> Result<(usize, bool), HttpError> {
    if body_start > buf.len() {
        return Err(HttpError::InvalidResponse);
    }
    let end = body_start.saturating_add(body_len).min(buf.len());
    let mut read = body_start;
    let mut write = body_start;

    loop {
        let Some(line_end) = (read..end.saturating_sub(1))
            .find(|&i| buf[i] == b'\r' && buf[i + 1] == b'\n')
        else {
            return if allow_partial {
                Ok((write - body_start, false))
            } else {
                Err(HttpError::InvalidResponse)
            };
        };
        let size_str = core::str::from_utf8(&buf[read..line_end])
            .map_err(|_| HttpError::InvalidResponse)?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        if size_str.is_empty() || !size_str.bytes().all(|b| b.is_ascii_hexdigit()) {
            return if allow_partial && write > body_start {
                Ok((write - body_start, false))
            } else {
                Err(HttpError::InvalidResponse)
            };
        }
        let chunk_sz =
            usize::from_str_radix(size_str, 16).map_err(|_| HttpError::InvalidResponse)?;
        read = line_end + 2;
        if chunk_sz == 0 {
            if read + 2 > end {
                return if allow_partial {
                    Ok((write - body_start, false))
                } else {
                    Err(HttpError::InvalidResponse)
                };
            }
            // RFC 9112 §7.1: terminating `0\r\n` is followed immediately by `\r\n` (empty trailers)
            // OR one or more trailer header lines terminated by `\r\n\r\n`.
            if buf[read] == b'\r' && buf[read + 1] == b'\n' {
                return Ok((write - body_start, true));
            }
            let has_trailer_end =
                (read..end.saturating_sub(3)).any(|i| &buf[i..i + 4] == b"\r\n\r\n");
            if has_trailer_end {
                return Ok((write - body_start, true));
            }
            return if allow_partial {
                Ok((write - body_start, false))
            } else {
                Err(HttpError::InvalidResponse)
            };
        }
        let Some(chunk_end) = read.checked_add(chunk_sz) else {
            return Err(HttpError::InvalidResponse);
        };
        if chunk_end > end {
            if allow_partial {
                let avail = end.saturating_sub(read);
                if avail > 0 {
                    buf.copy_within(read..end, write);
                    write += avail;
                }
                return Ok((write - body_start, false));
            }
            return Err(HttpError::InvalidResponse);
        }
        buf.copy_within(read..chunk_end, write);
        write += chunk_sz;
        read = chunk_end;
        let Some(crlf_end) = read.checked_add(2) else {
            return Err(HttpError::InvalidResponse);
        };
        if crlf_end > end {
            return if allow_partial {
                Ok((write - body_start, false))
            } else {
                Err(HttpError::InvalidResponse)
            };
        }
        if buf[read] != b'\r' || buf[read + 1] != b'\n' {
            return Err(HttpError::InvalidResponse);
        }
        read = crlf_end;
    }
}

/// Decodes `Transfer-Encoding: chunked` body in place inside `buf[body_start..body_start+body_len]`.
pub fn decode_chunked_in_place(
    buf: &mut [u8],
    body_start: usize,
    body_len: usize,
) -> Result<usize, HttpError> {
    let (decoded, _) = decode_chunked_partial_in_place(buf, body_start, body_len, false)?;
    Ok(decoded)
}
