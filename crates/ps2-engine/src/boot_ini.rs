//! Zero-allocation `#![no_std]` parser and PS2 boot prober for `rustedps2.ini`.
//!
//! Controls whether the RustedPS2 startup logo splash screen appears at boot and its duration.

use ps2_formats::fnv1a_64;
use ps2_io::vfs::RpakSliceReader;

/// Parsed startup preferences from `rustedps2.ini`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BootIniConfig {
    pub show_logo: bool,
    pub logo_duration_secs: f32,
    pub has_show_logo_override: bool,
}

impl Default for BootIniConfig {
    fn default() -> Self {
        Self {
            show_logo: true,
            logo_duration_secs: 2.4,
            has_show_logo_override: false,
        }
    }
}

#[inline]
fn strip_ini_comment(raw: &str) -> &str {
    let bytes = raw.as_bytes();
    let mut in_quotes = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            in_quotes = !in_quotes;
        } else if !in_quotes && (b == b';' || b == b'#') {
            return &raw[..i];
        }
        i += 1;
    }
    raw
}

#[inline]
fn unquote(raw: &str) -> &str {
    let t = raw.trim();
    if let Some(s) = t.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        s.trim()
    } else if let Some(s) = t.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        s.trim()
    } else {
        t
    }
}

fn parse_bool_token(raw: &str) -> Option<bool> {
    let v = unquote(raw);
    if v.eq_ignore_ascii_case("true")
        || v == "1"
        || v.eq_ignore_ascii_case("yes")
        || v.eq_ignore_ascii_case("on")
        || v.eq_ignore_ascii_case("sim")
    {
        Some(true)
    } else if v.eq_ignore_ascii_case("false")
        || v == "0"
        || v.eq_ignore_ascii_case("no")
        || v.eq_ignore_ascii_case("off")
        || v.eq_ignore_ascii_case("nao")
    {
        Some(false)
    } else {
        None
    }
}

fn parse_positive_f32(raw: &str) -> Option<f32> {
    let s = unquote(raw);
    if s.is_empty() {
        return None;
    }
    let mut int_part: u32 = 0;
    let mut frac_part: u32 = 0;
    let mut frac_div: f32 = 1.0;
    let mut seen_dot = false;
    let mut seen_digit = false;

    for b in s.bytes() {
        match b {
            b'0'..=b'9' => {
                seen_digit = true;
                let d = u32::from(b - b'0');
                if !seen_dot {
                    int_part = int_part.saturating_mul(10).saturating_add(d);
                } else if frac_div < 10_000.0 {
                    frac_part = frac_part.saturating_mul(10).saturating_add(d);
                    frac_div *= 10.0;
                }
            }
            b'.' if !seen_dot => seen_dot = true,
            _ => return None,
        }
    }
    if !seen_digit {
        return None;
    }
    Some((int_part as f32) + (frac_part as f32) / frac_div)
}

#[inline]
fn is_boot_section(sec: &str) -> bool {
    sec.is_empty()
        || sec.eq_ignore_ascii_case("boot")
        || sec.eq_ignore_ascii_case("splash")
        || sec.eq_ignore_ascii_case("rustedps2")
}

/// Parses `[boot]` settings from `rustedps2.ini` (UTF-8 BOM, `#`/`;` comments, case-insensitive).
pub fn parse_boot_ini(text: &str) -> BootIniConfig {
    let clean = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut cfg = BootIniConfig::default();
    let mut section = "";

    for raw_line in clean.lines() {
        let line = strip_ini_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(sec) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = sec.trim();
            continue;
        }
        if !is_boot_section(section) {
            continue;
        }
        let Some((raw_k, raw_v)) = line.split_once('=') else {
            continue;
        };
        let key = raw_k.trim();
        let val = raw_v.trim();
        if key.eq_ignore_ascii_case("show_logo")
            || key.eq_ignore_ascii_case("boot_logo")
            || key.eq_ignore_ascii_case("splash_logo")
            || key.eq_ignore_ascii_case("logo")
            || key.eq_ignore_ascii_case("enable_logo")
        {
            if let Some(enabled) = parse_bool_token(val) {
                cfg.show_logo = enabled;
                cfg.has_show_logo_override = true;
            }
        } else if key.eq_ignore_ascii_case("logo_duration")
            || key.eq_ignore_ascii_case("splash_duration")
            || key.eq_ignore_ascii_case("duration")
        {
            if let Some(secs) = parse_positive_f32(val) {
                cfg.logo_duration_secs = secs.clamp(0.2, 8.0);
            }
        }
    }
    cfg
}

/// Parses `rustedps2.ini` from raw bytes, cleanly truncating at a UTF-8 char boundary if a fixed
/// read buffer split a multibyte sequence.
pub fn parse_boot_ini_bytes(bytes: &[u8]) -> BootIniConfig {
    let text = match core::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(err) => core::str::from_utf8(&bytes[..err.valid_up_to()]).unwrap_or(""),
    };
    parse_boot_ini(text)
}

/// Resolves runtime `rustedps2.ini` from `host:`, `mc0:`, or fallback `.rpak` entry `"rustedps2.ini"`.
pub fn probe_boot_ini(rpak_bytes: Option<&[u8]>) -> BootIniConfig {
    #[cfg(target_arch = "mips")]
    {
        use ps2_io::fileio::hw::{fio_init, FileHandle};
        use ps2_io::fileio::{OpenFlags, VfsReadSeek};

        if fio_init().is_ok() {
            const PATHS: [&str; 4] = [
                "host:rustedps2.ini",
                "host:RUSTEDPS2.INI",
                "mc0:/RUSTEDPS2/RUSTEDPS2.INI",
                "cdrom0:\\RUSTEDPS2.INI;1",
            ];
            let mut buf = [0u8; 512];
            for path in PATHS {
                if let Ok(mut file) = FileHandle::open(path, OpenFlags::RDONLY) {
                    if let Ok(n) = file.read(&mut buf) {
                        return parse_boot_ini_bytes(&buf[..n]);
                    }
                }
            }
        }
    }

    if let Some(rpak) = rpak_bytes {
        if let Ok(idx) = RpakSliceReader::parse(rpak) {
            if let Ok((slice, _)) = idx.find_by_hash(fnv1a_64("rustedps2.ini")) {
                return parse_boot_ini_bytes(slice);
            }
        }
    }

    BootIniConfig::default()
}
