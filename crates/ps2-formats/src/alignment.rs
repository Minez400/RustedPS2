/// A 128-bit (16-byte) quadword aligned on a 16-byte boundary, matching the
/// Emotion Engine DMAC, VIF, GIF, and VU bus transfer width.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Qword {
    lo: u64,
    hi: u64,
}

impl Qword {
    pub const ZERO: Self = Self { lo: 0, hi: 0 };

    #[inline]
    pub const fn from_u64_pair(lo: u64, hi: u64) -> Self {
        Self { lo, hi }
    }

    #[inline]
    pub const fn from_u32_quad(w0: u32, w1: u32, w2: u32, w3: u32) -> Self {
        let lo = (w0 as u64) | ((w1 as u64) << 32);
        let hi = (w2 as u64) | ((w3 as u64) << 32);
        Self { lo, hi }
    }

    #[inline]
    pub const fn lo(self) -> u64 {
        self.lo
    }

    #[inline]
    pub const fn hi(self) -> u64 {
        self.hi
    }
}

/// Wrapper enforcing 16-byte DMA alignment for any contained value.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Align16<T>(pub T);

impl<T> Align16<T> {
    #[inline]
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    #[inline]
    pub const fn get(&self) -> &T {
        &self.0
    }

    #[inline]
    pub fn get_mut(&mut self) -> &mut T {
        &mut self.0
    }
}
