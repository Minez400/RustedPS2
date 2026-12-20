//! Zero-allocation `#![no_std]` URL parser and RFC 3986 relative URL resolver for HTTP/1.1 & `file://`.

use core::fmt::Write;

use crate::http::HttpError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedUrl<'a> {
    pub scheme: &'a str,
    pub host: &'a str,
    pub port: u16,
    pub path: &'a str,
}

impl ParsedUrl<'_> {
    #[inline]
    pub fn is_https(&self) -> bool {
        self.scheme.eq_ignore_ascii_case("https")
    }

    #[inline]
    pub fn default_port(&self) -> u16 {
        if self.is_https() { 443 } else { 80 }
    }
}

pub(crate) struct SliceWriter<'a> {
    pub(crate) buf: &'a mut [u8],
    pub(crate) len: usize,
}

impl<'a> SliceWriter<'a> {
    pub(crate) fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, len: 0 }
    }

    pub(crate) fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl Write for SliceWriter<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let b = s.as_bytes();
        if self.len + b.len() > self.buf.len() {
            return Err(core::fmt::Error);
        }
        self.buf[self.len..self.len + b.len()].copy_from_slice(b);
        self.len += b.len();
        Ok(())
    }
}

fn has_forbidden_url_chars(s: &str) -> bool {
    s.bytes()
        .any(|b| b <= 0x20 || b == 0x7F || b == b'\r' || b == b'\n')
}

/// Parses `http[s]://host[:port][/path[?query]]` (defaults to `http://` when no scheme is present).
pub fn parse_url(raw: &str) -> Result<ParsedUrl<'_>, HttpError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || has_forbidden_url_chars(trimmed) {
        return Err(HttpError::InvalidUrl);
    }
    let no_frag = trimmed.split('#').next().unwrap_or("");
    if no_frag.is_empty() {
        return Err(HttpError::InvalidUrl);
    }
    let (scheme_raw, rest) = if let Some((s, after)) = no_frag.split_once("://") {
        (s, after)
    } else {
        ("http", no_frag)
    };
    let (scheme, default_port) = if scheme_raw.eq_ignore_ascii_case("https") {
        ("https", 443u16)
    } else if scheme_raw.eq_ignore_ascii_case("http") {
        ("http", 80u16)
    } else {
        return Err(HttpError::InvalidUrl);
    };

    let split_at = rest.find(['/', '?']);
    let (authority, path) = match split_at {
        Some(idx) if rest.as_bytes()[idx] == b'/' => (&rest[..idx], &rest[idx..]),
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err(HttpError::InvalidUrl);
    }

    let (host, port) = if let Some((h, p_str)) = authority.rsplit_once(':') {
        let port = p_str.parse::<u16>().map_err(|_| HttpError::InvalidUrl)?;
        if port == 0 {
            return Err(HttpError::InvalidUrl);
        }
        (h, port)
    } else {
        (authority, default_port)
    };
    if host.is_empty()
        || host.contains(':')
        || has_forbidden_url_chars(host)
        || has_forbidden_url_chars(path)
    {
        return Err(HttpError::InvalidUrl);
    }

    Ok(ParsedUrl {
        scheme,
        host,
        port,
        path,
    })
}

fn starts_with_icase(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

fn has_scheme_prefix(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    for &b in &bytes[1..] {
        if b == b':' {
            return true;
        }
        if !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')) {
            return false;
        }
    }
    false
}

/// Resolves an HTML `href` (absolute, `//host`, `/root`, `?query`, or relative `page.html`)
/// against `http://` or `file://` `base_url`.
pub fn resolve_relative_url<'a>(
    base_url: &str,
    href: &str,
    out: &'a mut [u8],
) -> Option<&'a str> {
    let h = href.trim();
    if h.is_empty() || h.starts_with('#') {
        return None;
    }
    let mut w = SliceWriter::new(out);
    if starts_with_icase(h, "http://")
        || starts_with_icase(h, "https://")
        || starts_with_icase(h, "about:")
        || starts_with_icase(h, "file://")
    {
        w.write_str(h).ok()?;
        let n = w.len;
        return core::str::from_utf8(&out[..n]).ok();
    }
    if has_scheme_prefix(h) {
        // Non-navigable schemes such as `mailto:` or `javascript:`.
        return None;
    }
    if let Some(after) = h.strip_prefix("//") {
        let base_scheme = if starts_with_icase(base_url.trim(), "https://") {
            "https"
        } else {
            "http"
        };
        write!(w, "{base_scheme}://{after}").ok()?;
        let n = w.len;
        return core::str::from_utf8(&out[..n]).ok();
    }

    // Local `file://` base resolution (e.g., `file://host:index.html` + `guide.html` -> `file://host:guide.html`).
    if starts_with_icase(base_url.trim(), "file://") {
        let base_trimmed = base_url.trim();
        let after_scheme = &base_trimmed[7..];
        let base_no_q = after_scheme.split(['?', '#']).next().unwrap_or("");
        let h_no_frag = h.split('#').next().unwrap_or("");
        if h_no_frag.is_empty() {
            return None;
        }
        if h_no_frag.starts_with('/') {
            let trimmed = h_no_frag.trim_start_matches('/');
            if let Some(colon) = base_no_q.find(':') {
                let has_root_slash = base_no_q.as_bytes().get(colon + 1) == Some(&b'/');
                if has_root_slash {
                    write!(w, "file://{}/{trimmed}", &base_no_q[..=colon]).ok()?;
                } else {
                    write!(w, "file://{}{trimmed}", &base_no_q[..=colon]).ok()?;
                }
            } else {
                write!(w, "file://{h_no_frag}").ok()?;
            }
        } else if let Some(slash) = base_no_q.rfind('/') {
            write!(w, "file://{}{h_no_frag}", &base_no_q[..=slash]).ok()?;
        } else if let Some(colon) = base_no_q.rfind(':') {
            write!(w, "file://{}{h_no_frag}", &base_no_q[..=colon]).ok()?;
        } else {
            write!(w, "file://{h_no_frag}").ok()?;
        }
        let n = w.len;
        return core::str::from_utf8(&out[..n]).ok();
    }

    let base = parse_url(base_url).ok()?;
    let scheme = base.scheme;
    let port_fmt = base.port != base.default_port();
    let h_no_frag = h.split('#').next().unwrap_or("");
    if h_no_frag.is_empty() {
        return None;
    }
    let mut path_tmp = [0u8; 512];
    let mut norm_tmp = [0u8; 512];
    let final_path: &str = if h_no_frag.starts_with('/') {
        normalize_dot_segments(h_no_frag, &mut norm_tmp)?
    } else if h_no_frag.starts_with('?') {
        let base_no_q = base.path.split('?').next().unwrap_or("/");
        let path_prefix = if base_no_q.is_empty() { "/" } else { base_no_q };
        let mut pw = SliceWriter::new(&mut path_tmp);
        write!(pw, "{path_prefix}{h_no_frag}").ok()?;
        let n = pw.len;
        core::str::from_utf8(&path_tmp[..n]).ok()?
    } else {
        let base_no_q = base.path.split('?').next().unwrap_or("/");
        let dir = match base_no_q.rfind('/') {
            Some(i) => &base_no_q[..=i],
            None => "/",
        };
        let mut pw = SliceWriter::new(&mut path_tmp);
        write!(pw, "{dir}{h_no_frag}").ok()?;
        let n = pw.len;
        let combined = core::str::from_utf8(&path_tmp[..n]).ok()?;
        normalize_dot_segments(combined, &mut norm_tmp)?
    };
    if port_fmt {
        write!(w, "{scheme}://{}:{}{final_path}", base.host, base.port).ok()?;
    } else {
        write!(w, "{scheme}://{}{final_path}", base.host).ok()?;
    }
    let n = w.len;
    core::str::from_utf8(&out[..n]).ok()
}

fn normalize_dot_segments<'a>(path: &str, out: &'a mut [u8]) -> Option<&'a str> {
    let (raw_path, suffix) = match path.find(['?', '#']) {
        Some(idx) => (&path[..idx], &path[idx..]),
        None => (path, ""),
    };
    let trailing_slash = raw_path.ends_with('/')
        || raw_path.ends_with("/.")
        || raw_path.ends_with("/..")
        || raw_path == "."
        || raw_path == "..";
    let mut segs: [&str; 64] = [""; 64];
    let mut count = 0usize;
    for seg in raw_path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                count = count.saturating_sub(1);
            }
            other => {
                if count >= segs.len() {
                    return None;
                }
                segs[count] = other;
                count += 1;
            }
        }
    }
    let mut w = SliceWriter::new(out);
    if count == 0 {
        w.write_str("/").ok()?;
    } else {
        for s in &segs[..count] {
            w.write_str("/").ok()?;
            w.write_str(s).ok()?;
        }
        if trailing_slash {
            w.write_str("/").ok()?;
        }
    }
    w.write_str(suffix).ok()?;
    let n = w.len;
    core::str::from_utf8(&out[..n]).ok()
}
