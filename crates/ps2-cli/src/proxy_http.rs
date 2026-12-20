//! Shared HTTP response formatting, query-string percent-decoding, and SSRF guard helpers
//! for `rps2 proxy`.

use std::io::Write;
use std::net::TcpStream;

/// Writes a complete HTTP/1.1 response with `Content-Length` and `Connection: close`.
pub fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        405 => "Method Not Allowed",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let hdr = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(hdr.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

pub fn write_html(stream: &mut TcpStream, status: u16, body: &[u8]) -> std::io::Result<()> {
    write_http_response(stream, status, "text/html; charset=utf-8", body)
}

pub fn write_plain(stream: &mut TcpStream, status: u16, body: &[u8]) -> std::io::Result<()> {
    write_http_response(stream, status, "text/plain; charset=utf-8", body)
}

/// Extracts and percent-decodes a query parameter `key` from `path` (e.g. `"/yt?q=ps2"`).
pub fn extract_query_param(path: &str, key: &str) -> Option<String> {
    let (_, query) = path.split_once('?')?;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(percent_decode(v));
            }
        }
    }
    None
}

/// Extracts and percent-decodes the `url=` query parameter from `/?url=...`.
pub fn parse_proxy_query_url(path: &str) -> Option<String> {
    extract_query_param(path, "url").filter(|s| !s.is_empty())
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(hi), Some(lo)) = (hex_nibble(b[i + 1]), hex_nibble(b[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
            out.push(b[i]);
            i += 1;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[inline]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

/// Returns `true` if `ip` is a globally routable public IP address (blocking loopback, private,
/// link-local, CGNAT, ULA, multicast, unspecified, and IPv4-mapped private IPv6 ranges).
pub fn is_public_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_multicast()
                || v4.is_unspecified()
                || o[0] == 0
                || (o[0] == 100 && (64..=127).contains(&o[1])) // RFC 6598 CGNAT 100.64.0.0/10
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // Benchmarking 198.18.0.0/15
                || o[0] >= 240)
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_public_ip(std::net::IpAddr::V4(mapped));
            }
            let seg = v6.segments();
            let is_ula = (seg[0] & 0xFE00) == 0xFC00; // fc00::/7
            let is_link_local = (seg[0] & 0xFFC0) == 0xFE80; // fe80::/10
            let is_site_local = (seg[0] & 0xFFC0) == 0xFEC0; // fec0::/10
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || is_ula
                || is_link_local
                || is_site_local)
        }
    }
}

/// Allows only `http://` or `https://` URLs targeting public hosts (SSRF protection).
/// Rejects IPv4/IPv6 loopback (`[::1]`, `127.0.0.0/8`), private/link-local/CGNAT/ULA ranges,
/// IPv4-mapped IPv6 literals, octal/hex/integer shorthand IPs, credentials (`@`), and `.local` hosts.
pub fn is_safe_public_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let authority = rest
        .split(['/', '?', '#', '\\'])
        .next()
        .unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.bytes().any(|b| b <= b' ') {
        return false;
    }

    let host = if let Some(after_open) = authority.strip_prefix('[') {
        let Some(close) = after_open.find(']') else {
            return false;
        };
        let ip_part = &after_open[..close];
        let trailing = &after_open[close + 1..];
        if !trailing.is_empty() {
            let Some(port) = trailing.strip_prefix(':') else {
                return false;
            };
            if port.is_empty() || port.parse::<u16>().is_err() {
                return false;
            }
        }
        // Strip optional IPv6 zone index (`%...`) before parsing, rejecting zone-scoped addresses.
        if ip_part.contains('%') {
            return false;
        }
        let Ok(v6) = ip_part.parse::<std::net::Ipv6Addr>() else {
            return false;
        };
        return is_public_ip(std::net::IpAddr::V6(v6));
    } else {
        // Unbracketed authority: reject multiple colons (bare IPv6 without brackets).
        let mut parts = authority.split(':');
        let h = parts.next().unwrap_or("");
        if let Some(port) = parts.next() {
            if port.is_empty() || port.parse::<u16>().is_err() || parts.next().is_some() {
                return false;
            }
        }
        h
    };

    let host = host.trim_end_matches('.');
    if host.is_empty() {
        return false;
    }

    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return is_public_ip(ip);
    }

    // Reject integer/hex/octal IPv4 shorthand tricks (e.g. `2130706433`, `0x7f000001`, `0177.0.0.1`).
    let labels: Vec<&str> = host.split('.').collect();
    if labels.iter().all(|lbl| {
        !lbl.is_empty()
            && (lbl.bytes().all(|b| b.is_ascii_digit())
                || lbl
                    .strip_prefix("0x")
                    .is_some_and(|hex| !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit())))
    }) {
        return false;
    }

    !(host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal"))
}
