//! Zero-allocation `#![no_std]` `browser.ini` persistence (`host:browser.ini` / `mc0:`).

use core::fmt::Write;

use crate::browser_errors::{copy_utf8_prefix, FixedWriter};

#[derive(Clone)]
pub struct BrowserConfig {
    pub homepage: [u8; 160],
    pub homepage_len: usize,
    pub light_theme: bool,
    pub reader_mode: bool,
    pub load_images: bool,
    pub proxy_url: [u8; 160],
    pub proxy_url_len: usize,
}

impl BrowserConfig {
    pub const fn defaults() -> Self {
        let mut cfg = Self {
            homepage: [0; 160],
            homepage_len: 10,
            light_theme: true,
            reader_mode: false,
            load_images: true,
            proxy_url: [0; 160],
            proxy_url_len: 0,
        };
        let home = b"about:home";
        let mut i = 0;
        while i < home.len() {
            cfg.homepage[i] = home[i];
            i += 1;
        }
        cfg
    }

    #[inline]
    pub fn homepage_str(&self) -> &str {
        core::str::from_utf8(&self.homepage[..self.homepage_len]).unwrap_or("about:home")
    }

    #[inline]
    pub fn proxy_url_str(&self) -> &str {
        core::str::from_utf8(&self.proxy_url[..self.proxy_url_len]).unwrap_or("")
    }

    pub fn set_proxy_url(&mut self, u: &str) {
        self.proxy_url_len = copy_utf8_prefix(u.trim(), &mut self.proxy_url);
    }

    /// Parses a `browser.ini` byte slice (ignoring `#`/`;` comments and empty lines).
    pub fn parse_ini(bytes: &[u8]) -> Self {
        let mut cfg = Self::defaults();
        for raw_line in bytes.split(|&b| b == b'\n') {
            let line = trim_ascii(raw_line.strip_suffix(b"\r").unwrap_or(raw_line));
            if line.is_empty() || line[0] == b'#' || line[0] == b';' || line[0] == b'[' {
                continue;
            }
            let Some(eq) = line.iter().position(|&b| b == b'=') else {
                continue;
            };
            let key = trim_ascii(&line[..eq]);
            let val = trim_ascii(&line[eq + 1..]);
            let Ok(val_str) = core::str::from_utf8(val) else {
                continue;
            };
            if key.eq_ignore_ascii_case(b"homepage") && !val_str.is_empty() {
                cfg.homepage_len = copy_utf8_prefix(val_str, &mut cfg.homepage);
            } else if key.eq_ignore_ascii_case(b"light_theme") {
                if let Some(b) = parse_bool(val) {
                    cfg.light_theme = b;
                }
            } else if key.eq_ignore_ascii_case(b"reader_mode") {
                if let Some(b) = parse_bool(val) {
                    cfg.reader_mode = b;
                }
            } else if key.eq_ignore_ascii_case(b"load_images") {
                if let Some(b) = parse_bool(val) {
                    cfg.load_images = b;
                }
            } else if key.eq_ignore_ascii_case(b"proxy_url") {
                cfg.set_proxy_url(val_str);
            }
        }
        cfg
    }

    /// Serializes this configuration into `browser.ini` format.
    pub fn format_ini(&self, out: &mut [u8]) -> usize {
        let mut len = 0usize;
        let _ = write!(
            FixedWriter(out, &mut len),
            "# RustedPS2 Browser Configuration\n\
             homepage={}\n\
             light_theme={}\n\
             reader_mode={}\n\
             load_images={}\n\
             proxy_url={}\n",
            self.homepage_str(),
            self.light_theme,
            self.reader_mode,
            self.load_images,
            self.proxy_url_str(),
        );
        len
    }

    /// Loads `browser.ini` from `host:browser.ini` (fallback `mc0:RUSTEDPS2/browser.ini`) on PS2.
    pub fn load_from_disk() -> Self {
        #[cfg(target_arch = "mips")]
        {
            use ps2::fs::{OpenFlags, VfsReadSeek};
            let mut buf = [0u8; 2048];
            for path in ["host:browser.ini", "mc0:RUSTEDPS2/browser.ini"] {
                if let Ok(mut f) = ps2::fs::Fs::open(path, OpenFlags::RDONLY) {
                    let mut got = 0usize;
                    while got < buf.len() {
                        match f.read(&mut buf[got..]) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => got += n,
                        }
                    }
                    if got > 0 {
                        return Self::parse_ini(&buf[..got]);
                    }
                }
            }
            Self::defaults()
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Self::defaults()
        }
    }

    /// Persists `browser.ini` to `host:browser.ini` when running on PS2/PCSX2.
    pub fn save_to_disk(&self) {
        #[cfg(target_arch = "mips")]
        {
            use ps2::fs::OpenFlags;
            let mut buf = [0u8; 1024];
            let len = self.format_ini(&mut buf);
            if let Ok(mut f) = ps2::fs::Fs::open(
                "host:browser.ini",
                OpenFlags(OpenFlags::WRONLY.0 | OpenFlags::CREAT.0 | OpenFlags::TRUNC.0),
            ) {
                let _ = f.write(&buf[..len]);
            }
        }
    }
}

fn trim_ascii(mut s: &[u8]) -> &[u8] {
    while let Some(&b) = s.first() {
        if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
            s = &s[1..];
        } else {
            break;
        }
    }
    while let Some(&b) = s.last() {
        if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
            s = &s[..s.len() - 1];
        } else {
            break;
        }
    }
    s
}

fn parse_bool(val: &[u8]) -> Option<bool> {
    if val.eq_ignore_ascii_case(b"true") || val == b"1" || val.eq_ignore_ascii_case(b"on") {
        Some(true)
    } else if val.eq_ignore_ascii_case(b"false") || val == b"0" || val.eq_ignore_ascii_case(b"off") {
        Some(false)
    } else {
        None
    }
}
