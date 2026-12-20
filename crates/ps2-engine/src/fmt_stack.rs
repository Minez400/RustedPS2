//! Zero-allocation fixed-capacity UTF-8 stack formatter (`core::fmt::Write`).
//! Ideal for PS2 HUD telemetry strings without any heap allocations.

use core::fmt::{self, Write};

/// Fixed-capacity UTF-8 string writer stored inline on the EE stack.
#[derive(Clone, Copy)]
pub struct StackWriter<const CAP: usize> {
    buf: [u8; CAP],
    len: usize,
}

impl<const CAP: usize> StackWriter<CAP> {
    #[inline]
    pub const fn new() -> Self {
        Self {
            buf: [0u8; CAP],
            len: 0,
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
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
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    /// Replaces the current contents with `s` (truncating cleanly on UTF-8 char boundaries).
    #[inline]
    pub fn set(&mut self, s: &str) {
        self.clear();
        let _ = self.write_str(s);
    }
}

impl<const CAP: usize> core::ops::Deref for StackWriter<CAP> {
    type Target = str;

    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl<const CAP: usize> AsRef<str> for StackWriter<CAP> {
    #[inline]
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

/// Ergonomic alias for a zero-allocation stack-allocated UTF-8 string (`StackStr<96>` by default).
pub type StackStr<const CAP: usize = 96> = StackWriter<CAP>;

/// Formats `secs` as `"MM:SS"` with zero heap allocation (clamping negative/NaN values to `00:00`).
pub fn fmt_time_mmss(secs: f32) -> StackWriter<16> {
    let total = if secs.is_finite() && secs > 0.0 {
        secs as u32
    } else {
        0
    };
    let mins = (total / 60).min(99);
    let rem = total % 60;
    let mut w = StackWriter::<16>::new();
    let _ = write!(w, "{mins:02}:{rem:02}");
    w
}

/// Formats `secs` as `"MM:SS.d"` (tenths of a second) with zero heap allocation.
pub fn fmt_time_tenths(secs: f32) -> StackWriter<16> {
    let tenths_total = if secs.is_finite() && secs > 0.0 {
        (secs * 10.0) as u32
    } else {
        0
    };
    let total_secs = tenths_total / 10;
    let tenths = tenths_total % 10;
    let mins = (total_secs / 60).min(99);
    let rem = total_secs % 60;
    let mut w = StackWriter::<16>::new();
    let _ = write!(w, "{mins:02}:{rem:02}.{tenths}");
    w
}

impl<const CAP: usize> Default for StackWriter<CAP> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const CAP: usize> Write for StackWriter<CAP> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let remaining = CAP.saturating_sub(self.len);
        if remaining == 0 {
            return Ok(());
        }
        let bytes = s.as_bytes();
        let copy_len = if bytes.len() <= remaining {
            bytes.len()
        } else {
            let mut end = remaining;
            while end > 0 && !s.is_char_boundary(end) {
                end -= 1;
            }
            end
        };
        self.buf[self.len..self.len + copy_len].copy_from_slice(&bytes[..copy_len]);
        self.len += copy_len;
        Ok(())
    }
}

/// Formats `args` into a stack buffer of capacity `CAP` with zero heap allocation.
#[inline]
pub fn format_stack<const CAP: usize>(args: fmt::Arguments<'_>) -> StackWriter<CAP> {
    let mut writer = StackWriter::<CAP>::new();
    let _ = writer.write_fmt(args);
    writer
}
