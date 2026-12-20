//! Video quality presets, YouTube URL routing, query helpers, and fast RGB5551 pixel packing.

use core::fmt::Write;

use crate::browser_errors::{copy_utf8_prefix, FixedWriter};

const DEFAULT_PROXY_BASE: &str = "http://10.0.2.2:8080";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoQuality {
    Low,
    Med,
    High,
}

impl VideoQuality {
    pub fn from_param(s: &str) -> Self {
        if s.eq_ignore_ascii_case("low") || s.eq_ignore_ascii_case("144p") {
            Self::Low
        } else if s.eq_ignore_ascii_case("high") || s.eq_ignore_ascii_case("216p") {
            Self::High
        } else {
            Self::Med
        }
    }

    pub const fn param(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Med => "med",
            Self::High => "high",
        }
    }

    pub const fn short_tag(self) -> &'static str {
        match self {
            Self::Low => "144P",
            Self::Med => "180P",
            Self::High => "216P",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "BAIXA 144P",
            Self::Med => "MEDIA 180P",
            Self::High => "ALTA 216P",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Low => Self::Med,
            Self::Med => Self::High,
            Self::High => Self::Low,
        }
    }
}

pub fn pack_tight_rgba_to_slot16(
    src_rgba: &[u8],
    w: u16,
    h: u16,
    slot_stride_px: u16,
    dst_u16: &mut [u8],
) {
    let rw = usize::from(w);
    let rh = usize::from(h);
    let stride = usize::from(slot_stride_px);
    for y in 0..rh {
        let s0 = y * rw * 4;
        let d0 = y * stride * 2;
        if s0 + rw * 4 > src_rgba.len() || d0 + rw * 2 > dst_u16.len() {
            break;
        }
        let srow = &src_rgba[s0..s0 + rw * 4];
        let drow = &mut dst_u16[d0..d0 + rw * 2];
        for x in 0..rw {
            let si = x * 4;
            let r = u16::from(srow[si] >> 3);
            let g = u16::from(srow[si + 1] >> 3);
            let b = u16::from(srow[si + 2] >> 3);
            let px = 0x8000u16 | (b << 10) | (g << 5) | r;
            let bytes = px.to_le_bytes();
            drow[x * 2] = bytes[0];
            drow[x * 2 + 1] = bytes[1];
        }
    }
}

pub fn find_crlfcrlf(buf: &[u8]) -> Option<usize> {
    buf.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|pos| pos + 4)
}

pub fn query_param<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    let (_, q) = url.split_once('?')?;
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(v.split('#').next().unwrap_or(v));
            }
        }
    }
    None
}

#[inline]
pub fn effective_proxy_base(configured: &str) -> &str {
    let t = configured.trim().trim_end_matches('/');
    if t.starts_with("http://") || t.starts_with("https://") {
        t
    } else {
        DEFAULT_PROXY_BASE
    }
}

pub fn resolve_youtube_stream_url<'a>(
    url: &str,
    proxy_configured: &str,
    out: &'a mut [u8],
) -> Option<&'a str> {
    let u = url.trim();
    if u.contains("/yt-stream?") {
        let n = copy_utf8_prefix(u, out);
        return core::str::from_utf8(&out[..n]).ok();
    }
    let id = extract_yt_id_from_url(u)?;
    let base = effective_proxy_base(proxy_configured);
    let mut len = 0usize;
    write!(FixedWriter(out, &mut len), "{base}/yt-stream?v={id}&q=med").ok()?;
    core::str::from_utf8(&out[..len]).ok()
}

pub fn resolve_youtube_portal_url<'a>(
    url: &str,
    proxy_configured: &str,
    out: &'a mut [u8],
) -> Option<&'a str> {
    let u = url.trim();
    let is_portal = u.eq_ignore_ascii_case("about:youtube")
        || u.eq_ignore_ascii_case("http://youtube.com")
        || u.eq_ignore_ascii_case("http://youtube.com/")
        || u.eq_ignore_ascii_case("https://youtube.com")
        || u.eq_ignore_ascii_case("https://youtube.com/")
        || u.eq_ignore_ascii_case("http://www.youtube.com")
        || u.eq_ignore_ascii_case("http://www.youtube.com/")
        || u.eq_ignore_ascii_case("https://www.youtube.com")
        || u.eq_ignore_ascii_case("https://www.youtube.com/");
    if !is_portal {
        return None;
    }
    let base = effective_proxy_base(proxy_configured);
    let mut len = 0usize;
    write!(FixedWriter(out, &mut len), "{base}/yt").ok()?;
    core::str::from_utf8(&out[..len]).ok()
}

fn extract_yt_id_from_url(url: &str) -> Option<&str> {
    if url.contains("youtube.com/watch") {
        let (_, q) = url.split_once('?')?;
        for pair in q.split('&') {
            if let Some(v) = pair.strip_prefix("v=") {
                let id = v.split('#').next().unwrap_or(v);
                if id.len() == 11 {
                    return Some(id);
                }
            }
        }
    }
    for marker in ["youtu.be/", "youtube.com/shorts/", "youtube.com/embed/"] {
        if let Some(pos) = url.find(marker) {
            let rest = &url[pos + marker.len()..];
            let id = rest.split(['?', '#', '/']).next().unwrap_or("");
            if id.len() == 11 {
                return Some(id);
            }
        }
    }
    None
}
