//! Zero-allocation `#![no_std]` game utilities: deterministic RNG and easing functions.

/// Fast deterministic `Xorshift32` pseudo-random generator (`#![no_std]`).
#[derive(Clone, Copy, Debug)]
pub struct Rng32 {
    state: u32,
}

impl Rng32 {
    #[inline]
    pub const fn new(seed: u32) -> Self {
        Self {
            state: if seed == 0 { 0x9E37_79B9 } else { seed },
        }
    }

    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        x
    }

    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        ((self.next_u32() & 0x00FF_FFFF) as f32) / 16_777_215.0
    }

    #[inline]
    pub fn range_u32(&mut self, min_inclusive: u32, max_exclusive: u32) -> u32 {
        if max_exclusive <= min_inclusive {
            return min_inclusive;
        }
        min_inclusive + (self.next_u32() % (max_exclusive - min_inclusive))
    }
}

/// Cubic Hermite smoothstep (`3t^2 - 2t^3`) clamped to `[0.0, 1.0]`.
#[inline]
pub fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Quadratic ease-out (`1 - (1 - t)^2`) clamped to `[0.0, 1.0]`.
#[inline]
pub fn ease_out_quad(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    let inv = 1.0 - x;
    1.0 - inv * inv
}
