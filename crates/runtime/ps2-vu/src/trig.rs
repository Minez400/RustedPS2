//! Pure-`f32` `#![no_std]` math primitives engineered for the R5900 single-precision COP1 FPU
//! (never promotes to `f64`, avoiding software-float traps on Emotion Engine).

use core::f32::consts::{FRAC_PI_2, PI, TAU};

#[inline]
pub fn abs_f32(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7FFF_FFFF)
}

/// Fast `#![no_std]` sine approximation on all `f32` angles (`max error < 0.0011`).
#[inline]
pub fn sin_f32(mut x: f32) -> f32 {
    const B: f32 = 4.0 / PI;
    const C: f32 = -4.0 / (PI * PI);
    const P: f32 = 0.225;

    // Range reduce to [-PI, PI]
    let k = ((x + PI) / TAU) as i32;
    x -= (k as f32) * TAU;
    if x > PI {
        x -= TAU;
    } else if x < -PI {
        x += TAU;
    }

    let y = B * x + C * x * abs_f32(x);
    P * (y * abs_f32(y) - y) + y
}

#[inline]
pub fn cos_f32(x: f32) -> f32 {
    sin_f32(x + FRAC_PI_2)
}

#[inline]
pub fn tan_f32(x: f32) -> f32 {
    sin_f32(x) / cos_f32(x)
}

/// Pure-`f32` square root via bit-level initial guess + 3 Newton-Raphson iterations.
#[inline]
pub fn sqrt_f32(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    let half = 0.5 * x;
    let i = 0x5F37_5A86u32.wrapping_sub(x.to_bits() >> 1);
    let mut inv = f32::from_bits(i);
    inv *= 1.5 - half * inv * inv;
    inv *= 1.5 - half * inv * inv;
    inv *= 1.5 - half * inv * inv;
    x * inv
}
