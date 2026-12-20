//! Zero-allocation `#![no_std]` RFC 6265 session HTTP cookie jar (`Set-Cookie` / `Cookie`).

#[derive(Clone, Copy)]
struct CookieEntry {
    host: [u8; 64],
    host_len: u8,
    path: [u8; 64],
    path_len: u8,
    name: [u8; 48],
    name_len: u8,
    value: [u8; 128],
    value_len: u8,
    secure: bool,
    include_subdomains: bool,
    /// Expiration timestamp in Unix seconds (`0` = session cookie, no fixed expiry).
    expires_unix: i64,
    last_used: u32,
    valid: bool,
}

impl CookieEntry {
    const EMPTY: Self = Self {
        host: [0; 64],
        host_len: 0,
        path: [0; 64],
        path_len: 0,
        name: [0; 48],
        name_len: 0,
        value: [0; 128],
        value_len: 0,
        secure: false,
        include_subdomains: false,
        expires_unix: 0,
        last_used: 0,
        valid: false,
    };

    fn host_str(&self) -> &str {
        core::str::from_utf8(&self.host[..usize::from(self.host_len)]).unwrap_or("")
    }

    fn path_str(&self) -> &str {
        core::str::from_utf8(&self.path[..usize::from(self.path_len)]).unwrap_or("/")
    }

    fn name_bytes(&self) -> &[u8] {
        &self.name[..usize::from(self.name_len)]
    }

    fn value_bytes(&self) -> &[u8] {
        &self.value[..usize::from(self.value_len)]
    }

    fn matches_request(&self, host: &str, path: &str, is_https: bool, now_unix: Option<i64>) -> bool {
        if !self.valid || (self.secure && !is_https) {
            return false;
        }
        if self.expires_unix > 0 {
            if let Some(now) = now_unix {
                if now >= self.expires_unix {
                    return false;
                }
            }
        }
        let ch = self.host_str();
        let host_ok = if self.include_subdomains {
            domain_matches(host, ch)
        } else {
            host.eq_ignore_ascii_case(ch)
        };
        host_ok && path_matches(path, self.path_str())
    }
}

/// Fixed-capacity zero-allocation in-memory session cookie jar.
pub struct CookieJar<const N: usize = 24> {
    entries: [CookieEntry; N],
    seq: u32,
}

impl<const N: usize> CookieJar<N> {
    pub const fn new() -> Self {
        Self {
            entries: [CookieEntry::EMPTY; N],
            seq: 1,
        }
    }

    pub fn clear(&mut self) {
        for e in &mut self.entries {
            e.valid = false;
        }
    }

    /// Parses and stores one `Set-Cookie` header value scoped to `(req_host, req_path)`.
    pub fn store_set_cookie(&mut self, req_host: &str, req_path: &str, header_val: &str) {
        self.store_set_cookie_at(req_host, req_path, header_val, true, None);
    }

    /// Parses and stores one `Set-Cookie` header with origin HTTPS flag and optional Unix clock
    /// (`now_unix`), enforcing CRLF injection protection, `Secure` origin rules, `Max-Age`, and `Expires`.
    pub fn store_set_cookie_at(
        &mut self,
        req_host: &str,
        req_path: &str,
        header_val: &str,
        is_https: bool,
        now_unix: Option<i64>,
    ) {
        let mut parts = header_val.split(';');
        let Some(first) = parts.next() else {
            return;
        };
        let Some((raw_name, raw_val)) = first.split_once('=') else {
            return;
        };
        let name = raw_name.trim();
        let val = raw_val.trim();
        if name.is_empty() || name.len() > 48 || val.len() > 128 {
            return;
        }
        // Reject CTLs, whitespace, semicolons, and DEL in cookie name or value (blocks CRLF injection).
        if name.bytes().any(|b| b <= 0x20 || b >= 0x7F || b == b';' || b == b'=') {
            return;
        }
        if val.bytes().any(|b| !(0x20..0x7F).contains(&b) || b == b';') {
            return;
        }

        let clean_req_host = req_host.trim().trim_end_matches('.');
        let mut target_host = clean_req_host;
        let mut include_subdomains = false;
        let mut target_path = default_cookie_path(req_path);
        let mut secure = false;
        let mut delete = false;
        let mut has_max_age = false;
        let mut expires_unix = 0i64;

        for attr in parts {
            let a = attr.trim();
            if a.is_empty() {
                continue;
            }
            if let Some((k, v)) = a.split_once('=') {
                let key = k.trim();
                let aval = v.trim();
                if key.eq_ignore_ascii_case("domain") {
                    let dom = aval.trim_start_matches('.').trim_end_matches('.');
                    if dom.is_empty() || !dom.contains('.') || !domain_matches(clean_req_host, dom) {
                        return; // Reject cross-domain or TLD cookie injection (RFC 6265 §5.3)
                    }
                    target_host = dom;
                    include_subdomains = true;
                } else if key.eq_ignore_ascii_case("path")
                    && aval.starts_with('/')
                    && !aval.bytes().any(|b| !(0x20..0x7F).contains(&b))
                {
                    target_path = aval;
                } else if key.eq_ignore_ascii_case("max-age") {
                    if let Ok(secs) = aval.parse::<i64>() {
                        has_max_age = true;
                        if secs <= 0 {
                            delete = true;
                        } else if let Some(now) = now_unix {
                            expires_unix = now.saturating_add(secs);
                        }
                    }
                } else if key.eq_ignore_ascii_case("expires") && !has_max_age {
                    if let Some(ts) = parse_http_date(aval) {
                        if let Some(now) = now_unix {
                            if ts <= now {
                                delete = true;
                            } else {
                                expires_unix = ts;
                            }
                        } else if ts <= 1_704_067_200 {
                            // Without a live wall clock, still honor historical deletion dates (e.g. 1970..2024).
                            delete = true;
                        } else {
                            expires_unix = ts;
                        }
                    }
                }
            } else if a.eq_ignore_ascii_case("secure") {
                secure = true;
            }
        }

        // RFC 6265bis §5.6: non-HTTPS origins cannot set `Secure` cookies.
        if secure && !is_https {
            return;
        }
        if target_host.is_empty() || target_host.len() > 64 || target_path.len() > 64 || N == 0 {
            return;
        }

        // Remove or update existing matching (host, path, name)
        for e in &mut self.entries {
            if e.valid
                && e.host_str().eq_ignore_ascii_case(target_host)
                && e.path_str() == target_path
                && e.name_bytes() == name.as_bytes()
            {
                // RFC 6265bis §5.6: non-HTTPS origins cannot overwrite or delete existing `Secure` cookies.
                if e.secure && !is_https {
                    return;
                }
                if delete {
                    e.valid = false;
                    return;
                }
                self.seq = self.seq.wrapping_add(1);
                e.value[..val.len()].copy_from_slice(val.as_bytes());
                e.value_len = val.len() as u8;
                e.secure = secure;
                e.include_subdomains = include_subdomains;
                e.expires_unix = expires_unix;
                e.last_used = self.seq;
                return;
            }
        }
        if delete {
            return;
        }

        // Pick empty or oldest slot
        let mut victim = 0usize;
        let mut oldest = u32::MAX;
        for (idx, e) in self.entries.iter().enumerate() {
            if !e.valid {
                victim = idx;
                break;
            }
            if e.last_used < oldest {
                oldest = e.last_used;
                victim = idx;
            }
        }

        self.seq = self.seq.wrapping_add(1);
        let slot = &mut self.entries[victim];
        slot.host[..target_host.len()].copy_from_slice(target_host.as_bytes());
        slot.host_len = target_host.len() as u8;
        slot.path[..target_path.len()].copy_from_slice(target_path.as_bytes());
        slot.path_len = target_path.len() as u8;
        slot.name[..name.len()].copy_from_slice(name.as_bytes());
        slot.name_len = name.len() as u8;
        slot.value[..val.len()].copy_from_slice(val.as_bytes());
        slot.value_len = val.len() as u8;
        slot.secure = secure;
        slot.include_subdomains = include_subdomains;
        slot.expires_unix = expires_unix;
        slot.last_used = self.seq;
        slot.valid = true;
    }

    /// Formats `Cookie: k1=v1; k2=v2\r\n` for matching cookies into `out`, returning bytes written (`0` if none).
    pub fn format_cookie_header(
        &self,
        host: &str,
        path: &str,
        is_https: bool,
        out: &mut [u8],
    ) -> usize {
        self.format_cookie_header_at(host, path, is_https, None, out)
    }

    /// Formats `Cookie: ...` filtering out cookies expired at `now_unix`.
    pub fn format_cookie_header_at(
        &self,
        host: &str,
        path: &str,
        is_https: bool,
        now_unix: Option<i64>,
        out: &mut [u8],
    ) -> usize {
        let prefix = b"Cookie: ";
        if out.len() < prefix.len() + 2 {
            return 0;
        }
        let mut pos = 0usize;
        let mut count = 0usize;
        let clean_host = host.trim().trim_end_matches('.');
        let clean_path = path.split('?').next().unwrap_or("/");

        for e in &self.entries {
            if !e.matches_request(clean_host, clean_path, is_https, now_unix) {
                continue;
            }
            let nb = e.name_bytes();
            let vb = e.value_bytes();
            let sep = if count == 0 { prefix.len() } else { 2 };
            let need = sep + nb.len() + 1 + vb.len() + 2;
            if pos + need > out.len() {
                break;
            }
            if count == 0 {
                out[..prefix.len()].copy_from_slice(prefix);
                pos = prefix.len();
            } else {
                out[pos] = b';';
                out[pos + 1] = b' ';
                pos += 2;
            }
            out[pos..pos + nb.len()].copy_from_slice(nb);
            pos += nb.len();
            out[pos] = b'=';
            pos += 1;
            out[pos..pos + vb.len()].copy_from_slice(vb);
            pos += vb.len();
            count += 1;
        }
        if count == 0 {
            return 0;
        }
        out[pos] = b'\r';
        out[pos + 1] = b'\n';
        pos + 2
    }
}

impl<const N: usize> Default for CookieJar<N> {
    fn default() -> Self {
        Self::new()
    }
}

/// Parses an RFC 6265 / IMF-fixdate HTTP `Expires` timestamp into Unix seconds since 1970-01-01Z.
/// Supports `"Thu, 01 Jan 1970 00:00:00 GMT"` and `"Thu, 01-Jan-1970 00:00:00 GMT"`.
pub fn parse_http_date(raw: &str) -> Option<i64> {
    let mut tokens = raw
        .split(|c: char| c.is_ascii_whitespace() || c == ',' || c == '-')
        .filter(|s| !s.is_empty());
    let mut day: Option<u32> = None;
    let mut month: Option<u32> = None;
    let mut year: Option<i64> = None;
    let mut time: Option<(u32, u32, u32)> = None;

    for tok in &mut tokens {
        if tok.contains(':') && time.is_none() {
            let mut hms = tok.split(':');
            let h = hms.next()?.parse::<u32>().ok()?;
            let m = hms.next()?.parse::<u32>().ok()?;
            let s = hms.next()?.parse::<u32>().ok()?;
            if h <= 23 && m <= 59 && s <= 60 {
                time = Some((h, m, s));
            }
        } else if month.is_none() && tok.len() >= 3 && tok.as_bytes()[0].is_ascii_alphabetic() {
            month = match &tok.as_bytes()[..3] {
                b if b.eq_ignore_ascii_case(b"jan") => Some(1),
                b if b.eq_ignore_ascii_case(b"feb") => Some(2),
                b if b.eq_ignore_ascii_case(b"mar") => Some(3),
                b if b.eq_ignore_ascii_case(b"apr") => Some(4),
                b if b.eq_ignore_ascii_case(b"may") => Some(5),
                b if b.eq_ignore_ascii_case(b"jun") => Some(6),
                b if b.eq_ignore_ascii_case(b"jul") => Some(7),
                b if b.eq_ignore_ascii_case(b"aug") => Some(8),
                b if b.eq_ignore_ascii_case(b"sep") => Some(9),
                b if b.eq_ignore_ascii_case(b"oct") => Some(10),
                b if b.eq_ignore_ascii_case(b"nov") => Some(11),
                b if b.eq_ignore_ascii_case(b"dec") => Some(12),
                _ => None,
            };
        } else if tok.bytes().all(|b| b.is_ascii_digit()) {
            let n = tok.parse::<i64>().ok()?;
            if day.is_none() && (1..=31).contains(&n) {
                day = Some(n as u32);
            } else if year.is_none() {
                let y = if (0..=69).contains(&n) {
                    2000 + n
                } else if (70..=99).contains(&n) {
                    1900 + n
                } else if n >= 1601 {
                    n
                } else {
                    return None;
                };
                year = Some(y);
            }
        }
    }

    let (d, mo, y, (hh, mm, ss)) = (day?, month?, year?, time?);
    let y_adj = if mo <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = (y_adj - era * 400) as u64;
    let m64 = u64::from(mo);
    let d64 = u64::from(d);
    let doy = (153 * (if m64 > 2 { m64 - 3 } else { m64 + 9 }) + 2) / 5 + d64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    Some(days * 86_400 + i64::from(hh) * 3600 + i64::from(mm) * 60 + i64::from(ss))
}

fn domain_matches(host: &str, domain: &str) -> bool {
    if host.eq_ignore_ascii_case(domain) {
        return true;
    }
    if host.len() > domain.len() {
        let split = host.len() - domain.len();
        host.as_bytes()[split - 1] == b'.' && host[split..].eq_ignore_ascii_case(domain)
    } else {
        false
    }
}

fn path_matches(req_path: &str, cookie_path: &str) -> bool {
    if req_path == cookie_path {
        return true;
    }
    if req_path.starts_with(cookie_path) {
        return cookie_path.ends_with('/')
            || req_path.as_bytes().get(cookie_path.len()) == Some(&b'/');
    }
    false
}

fn default_cookie_path(req_path: &str) -> &str {
    let no_q = req_path.split('?').next().unwrap_or("/");
    if !no_q.starts_with('/') {
        return "/";
    }
    match no_q.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &no_q[..i],
    }
}
