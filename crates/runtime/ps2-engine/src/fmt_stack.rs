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
        // Safety: `write_str` only appends complete UTF-8 sequences aligned to char boundaries.
        unsafe { core::str::from_utf8_unchecked(&self.buf[..self.len]) }
    }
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
