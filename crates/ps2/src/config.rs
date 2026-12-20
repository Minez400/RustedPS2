//! Zero-allocation `#![no_std]` INI configuration parser (`ps2::config`).
//!
//! Supports `[section]` headers, `key = value` pairs, `#`/`;` full-line comments, UTF-8 BOM,
//! and typed helpers (`get`, `get_i32`, `get_bool`).

/// Single parsed INI entry borrowing directly from the input slice (zero copies).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IniEntry<'a> {
    pub section: &'a str,
    pub key: &'a str,
    pub value: &'a str,
}

/// Streams `(section, key, value)` pairs from `src` with zero allocations.
pub fn parse_ini_lines<'a>(src: &'a str, mut on_entry: impl FnMut(&'a str, &'a str, &'a str)) {
    let cleaned = src.strip_prefix('\u{FEFF}').unwrap_or(src);
    let mut section = "";
    for raw_line in cleaned.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            if let Some(end) = rest.find(']') {
                section = rest[..end].trim();
            }
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if !key.is_empty() {
                on_entry(section, key, val);
            }
        }
    }
}

/// Fixed-capacity borrowed INI lookup table (zero heap allocation).
#[derive(Clone, Debug)]
pub struct IniConfig<'a, const MAX: usize = 64> {
    entries: [IniEntry<'a>; MAX],
    len: usize,
}

impl<'a, const MAX: usize> IniConfig<'a, MAX> {
    /// Parses up to `MAX` key/value pairs from `src` (later duplicate keys in the same section win).
    pub fn parse(src: &'a str) -> Self {
        let mut cfg = Self {
            entries: [IniEntry {
                section: "",
                key: "",
                value: "",
            }; MAX],
            len: 0,
        };
        parse_ini_lines(src, |section, key, value| {
            for e in &mut cfg.entries[..cfg.len] {
                if e.section.eq_ignore_ascii_case(section) && e.key.eq_ignore_ascii_case(key) {
                    e.value = value;
                    return;
                }
            }
            if cfg.len < MAX {
                cfg.entries[cfg.len] = IniEntry {
                    section,
                    key,
                    value,
                };
                cfg.len += 1;
            }
        });
        cfg
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn entries(&self) -> &[IniEntry<'a>] {
        &self.entries[..self.len]
    }

    /// Looks up `key` inside `section` (case-insensitive ASCII match; pass `""` for top-level keys).
    pub fn get(&self, section: &str, key: &str) -> Option<&'a str> {
        self.entries[..self.len]
            .iter()
            .find(|e| e.section.eq_ignore_ascii_case(section) && e.key.eq_ignore_ascii_case(key))
            .map(|e| e.value)
    }

    /// Parses an `i32` setting, returning `None` if absent or malformed.
    pub fn get_i32(&self, section: &str, key: &str) -> Option<i32> {
        self.get(section, key)?.parse::<i32>().ok()
    }

    /// Parses a boolean setting (`true`/`1`/`yes`/`on` vs `false`/`0`/`no`/`off`).
    pub fn get_bool(&self, section: &str, key: &str) -> Option<bool> {
        let v = self.get(section, key)?;
        if v.eq_ignore_ascii_case("true")
            || v == "1"
            || v.eq_ignore_ascii_case("yes")
            || v.eq_ignore_ascii_case("on")
        {
            Some(true)
        } else if v.eq_ignore_ascii_case("false")
            || v == "0"
            || v.eq_ignore_ascii_case("no")
            || v.eq_ignore_ascii_case("off")
        {
            Some(false)
        } else {
            None
        }
    }
}
