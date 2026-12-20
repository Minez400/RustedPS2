//! Pure `#![no_std]` formatters, color helpers, and fast scalar math utilities.

use core::fmt::{self, Write};
use ps2::prelude::{rgba, Rgba32};

/// Fixed-capacity UTF-8 text buffer on the stack (`no_std`, zero heap allocation).
#[derive(Clone, Copy)]
pub struct StackStr<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackStr<N> {
    pub const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    pub fn set(&mut self, text: &str) {
        self.clear();
        let _ = self.write_str(text);
    }
}

impl<const N: usize> Write for StackStr<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let avail = N.saturating_sub(self.len);
        let bytes = s.as_bytes();
        let take = bytes.len().min(avail);
        let mut end = take;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        self.buf[self.len..self.len + end].copy_from_slice(&bytes[..end]);
        self.len += end;
        Ok(())
    }
}

/// Pure-core exponentiation by squaring (`base^exp`) without `std::f64::powi`.
#[inline]
pub fn pow_f64(mut base: f64, mut exp: u32) -> f64 {
    let mut acc = 1.0f64;
    while exp > 0 {
        if (exp & 1) != 0 {
            acc *= base;
        }
        base *= base;
        exp >>= 1;
    }
    acc
}

/// Pure-core `ceil(x)` for non-negative `f64` without overflowing `u64`.
#[inline]
pub fn ceil_f64(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    // Above 2^52 every IEEE-754 f64 is already an exact integer.
    if x >= 4_503_599_627_370_496.0 {
        return x;
    }
    let truncated = (x as u64) as f64;
    if x > truncated {
        truncated + 1.0
    } else {
        truncated
    }
}

/// Fast Newton-Raphson `sqrt(x)` for `#![no_std]` camera/projection math.
#[inline]
pub fn sqrt_f32(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    let mut y = x * 0.5 + 0.5;
    let mut i = 0;
    while i < 5 {
        y = 0.5 * (y + x / y);
        i += 1;
    }
    y
}

const SUFFIXES: [&str; 10] = ["", "K", "M", "B", "T", "Qa", "Qi", "Sx", "Sp", "Oc"];

/// Formats large Cookie Clicker counters compactly (`987`, `1.25K`, `3.42M`).
pub fn fmt_cubos(value: f64) -> StackStr<20> {
    let mut out = StackStr::<20>::new();
    let v = if value < 0.0 { 0.0 } else { value };
    if v < 1_000.0 {
        let int_val = v as u64;
        let _ = write!(out, "{}", int_val);
        return out;
    }
    fmt_scaled(&mut out, v);
    out
}

/// Formats fractional production rates (`0.6`, `16.0`, `1.75K`).
pub fn fmt_rate(value: f64) -> StackStr<20> {
    let mut out = StackStr::<20>::new();
    let v = if value < 0.0 { 0.0 } else { value };
    if v < 100.0 {
        let tenths = (v * 10.0 + 0.5) as u64;
        let _ = write!(out, "{}.{}", tenths / 10, tenths % 10);
        return out;
    }
    if v < 1_000.0 {
        let int_val = (v + 0.5) as u64;
        let _ = write!(out, "{}", int_val);
        return out;
    }
    fmt_scaled(&mut out, v);
    out
}

fn fmt_scaled<const N: usize>(out: &mut StackStr<N>, value: f64) {
    let mut scaled = value;
    let mut tier = 0usize;
    while scaled >= 1_000.0 && tier + 1 < SUFFIXES.len() {
        scaled /= 1_000.0;
        tier += 1;
    }
    if scaled >= 1_000_000_000_000.0 {
        let _ = write!(out, "999+{}", SUFFIXES[tier]);
        return;
    }
    let hundredths = (scaled * 100.0 + 0.5) as u64;
    let whole = hundredths / 100;
    let frac = hundredths % 100;
    if whole >= 100 {
        let _ = write!(out, "{}.{}{}", whole, frac / 10, SUFFIXES[tier]);
    } else {
        let _ = write!(out, "{}.{:02}{}", whole, frac, SUFFIXES[tier]);
    }
}

/// Formats elapsed seconds as `MM:SS` (or `HH:MM:SS` past 1 hour).
pub fn fmt_time(secs: f32) -> StackStr<12> {
    let mut out = StackStr::<12>::new();
    let total = (secs.max(0.0)) as u32;
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let s = total % 60;
    if hours > 0 {
        let _ = write!(out, "{}:{:02}:{:02}", hours, mins, s);
    } else {
        let _ = write!(out, "{:02}:{:02}", mins, s);
    }
    out
}

/// Returns `color` with GS-clamped translucency alpha (`0..=0x80`).
#[inline]
pub const fn with_alpha(c: Rgba32, alpha_gs: u8) -> Rgba32 {
    rgba(c.r, c.g, c.b, alpha_gs)
}

/// Scales RGB channels uniformly by `factor` while preserving original GS alpha.
#[inline]
pub fn scale_rgb(c: Rgba32, factor: f32) -> Rgba32 {
    let f = factor.max(0.0);
    let r = ((c.r as f32) * f).clamp(0.0, 255.0) as u8;
    let g = ((c.g as f32) * f).clamp(0.0, 255.0) as u8;
    let b = ((c.b as f32) * f).clamp(0.0, 255.0) as u8;
    rgba(r, g, b, c.a)
}