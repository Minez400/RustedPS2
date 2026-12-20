//! Pure-`f32` `#![no_std]` math primitives engineered for the R5900 single-precision COP1 FPU
//! (never promotes to `f64`, avoiding software-float traps on Emotion Engine).

use core::f32::consts::{FRAC_PI_2, PI, TAU};

#[inline]
pub fn abs_f32(x: f32) -> f32 {
    #[cfg(target_arch = "mips")]
    {
        let out: f32;
        // Safety: `abs.s` is a pure single-precision R5900 COP1 instruction (funct 0x05).
        unsafe {
            core::arch::asm!(
                "abs.s {out}, {x}",
                x = in(freg) x,
                out = lateout(freg) out,
                options(pure, nomem, nostack, preserves_flags),
            );
        }
        out
    }
    #[cfg(not(target_arch = "mips"))]
    {
        f32::from_bits(x.to_bits() & 0x7FFF_FFFF)
    }
}

/// Fast `#![no_std]` sine approximation on all `f32` angles (`max error < 0.0011`).
#[inline]
pub fn sin_f32(mut x: f32) -> f32 {
    const B: f32 = 4.0 / PI;
    const C: f32 = -4.0 / (PI * PI);
    const P: f32 = 0.225;
    const INV_TAU: f32 = 1.0 / TAU;

    if !x.is_finite() {
        return 0.0;
    }
    // Beyond ~8e6 rad, single-precision float ULP exceeds 0.5 rad and range reduction loses sign.
    if abs_f32(x) > 8.0e6 {
        return 0.0;
    }

    // Range reduce to [-PI, PI] using reciprocal multiply (avoids R5900 7-cycle DIV.S)
    let k = ((x + PI) * INV_TAU) as i32;
    x -= (k as f32) * TAU;
    if x > PI {
        x -= TAU;
    } else if x < -PI {
        x += TAU;
    }

    let y = B * x + C * x * abs_f32(x);
    (P * (y * abs_f32(y) - y) + y).clamp(-1.0, 1.0)
}

#[inline]
pub fn cos_f32(x: f32) -> f32 {
    sin_f32(x + FRAC_PI_2)
}

/// Fast `#![no_std]` simultaneous `(sin(x), cos(x))` with a single range reduction (`max error < 0.0011`).
#[inline]
pub fn sin_cos_f32(x: f32) -> (f32, f32) {
    const B: f32 = 4.0 / PI;
    const C: f32 = -4.0 / (PI * PI);
    const P: f32 = 0.225;
    const INV_TAU: f32 = 1.0 / TAU;

    if !x.is_finite() || abs_f32(x) > 8.0e6 {
        return (0.0, 1.0);
    }

    let k = ((x + PI) * INV_TAU) as i32;
    let mut r = x - (k as f32) * TAU;
    if r > PI {
        r -= TAU;
    } else if r < -PI {
        r += TAU;
    }

    let ys = B * r + C * r * abs_f32(r);
    let s = (P * (ys * abs_f32(ys) - ys) + ys).clamp(-1.0, 1.0);

    let mut rc = r + FRAC_PI_2;
    if rc > PI {
        rc -= TAU;
    }
    let yc = B * rc + C * rc * abs_f32(rc);
    let c = (P * (yc * abs_f32(yc) - yc) + yc).clamp(-1.0, 1.0);
    (s, c)
}

#[inline]
pub fn tan_f32(x: f32) -> f32 {
    let (s, c) = sin_cos_f32(x);
    if abs_f32(c) < 1e-6 {
        return if (s >= 0.0) == (c >= 0.0) { 1.0e6 } else { -1.0e6 };
    }
    s / c
}

/// Fast `#![no_std]` reciprocal square root `1 / sqrt(x)` (`0.0` for non-positive/NaN/+Inf).
/// Uses R5900 COP1 hardware `sqrt.s` + `div.s` on MIPS (14 cycles, full 24-bit precision) and
/// bit-hack + 3× Newton-Raphson on non-MIPS host targets.
#[inline]
pub fn rsqrt_f32(x: f32) -> f32 {
    if !x.is_finite() || x <= 0.0 {
        return 0.0;
    }
    #[cfg(target_arch = "mips")]
    {
        let s = sqrt_hw_f32(x);
        if s > 0.0 { 1.0 / s } else { 0.0 }
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let (scaled, undo) = if x < f32::MIN_POSITIVE {
            (x * 16_777_216.0, 4096.0)
        } else if x > 1.0e34 {
            (x * (1.0 / 16_777_216.0), 1.0 / 4096.0)
        } else {
            (x, 1.0)
        };
        let half = 0.5 * scaled;
        let i = 0x5F37_5A86u32.wrapping_sub(scaled.to_bits() >> 1);
        let mut inv = f32::from_bits(i);
        inv *= 1.5 - half * inv * inv;
        inv *= 1.5 - half * inv * inv;
        inv *= 1.5 - half * inv * inv;
        inv * undo
    }
}

#[cfg(target_arch = "mips")]
#[inline(always)]
fn sqrt_hw_f32(x: f32) -> f32 {
    let out: f32;
    // Safety: MIPS-II `sqrt.s` is legalized 1-to-1 into R5900 `SQRT.S fd, ft` by `ps2-elf-check`.
    unsafe {
        core::arch::asm!(
            "sqrt.s {out}, {x}",
            x = in(freg) x,
            out = lateout(freg) out,
            options(pure, nomem, nostack, preserves_flags),
        );
    }
    out
}

/// Pure-`f32` fast square root (hardware `sqrt.s` on R5900, handling `+Inf`, `NaN`, non-positive, and subnormals).
#[inline]
pub fn sqrt_f32(x: f32) -> f32 {
    if x.is_nan() || x <= 0.0 {
        return 0.0;
    }
    if x.is_infinite() {
        return f32::INFINITY;
    }
    #[cfg(target_arch = "mips")]
    {
        sqrt_hw_f32(x)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        x * rsqrt_f32(x)
    }
}

/// Fast `#![no_std]` `atan2(y, x)` in radians `[-PI, PI]` (`max error < 0.002 rad`).
pub fn atan2_f32(y: f32, x: f32) -> f32 {
    use core::f32::consts::FRAC_PI_4;

    if !x.is_finite() || !y.is_finite() || (x == 0.0 && y == 0.0) {
        return 0.0;
    }
    let ax = abs_f32(x);
    let ay = abs_f32(y);
    let (z, swapped) = if ax >= ay { (ay / ax, false) } else { (ax / ay, true) };
    let mut a = z * (FRAC_PI_4 - (z - 1.0) * (0.2447 + 0.0663 * z));
    if swapped {
        a = FRAC_PI_2 - a;
    }
    if x < 0.0 {
        a = PI - a;
    }
    if y < 0.0 {
        -a
    } else {
        a
    }
}

/// Fast `#![no_std]` `exp(-x)` for `x >= 0.0` (used by frame-rate-independent `damp_f32`).
pub fn exp_neg_f32(x: f32) -> f32 {
    const LN2: f32 = core::f32::consts::LN_2;
    const INV_LN2: f32 = core::f32::consts::LOG2_E;

    if x.is_nan() || x <= 0.0 {
        return 1.0;
    }
    if x >= 80.0 {
        return 0.0;
    }
    let k = (x * INV_LN2) as u32;
    let r = x - (k as f32) * LN2;
    // Evaluate `exp(-r)` directly via alternating Horner polynomial so we multiply instead of dividing (saves 7-cycle `div.s`).
    let nr = -r;
    let exp_neg_r = 1.0
        + nr * (1.0 + nr * (0.5 + nr * (0.166_666_67 + nr * (0.041_666_668 + nr * 0.008_333_334))));
    // Exact IEEE-754 power-of-two scale 2^(-k) in O(1) without shift loops (k <= 115 since x < 80).
    let pow2_neg_k = f32::from_bits((127u32.saturating_sub(k)) << 23);
    pow2_neg_k * exp_neg_r
}

/// Linear interpolation between `a` and `b` by factor `t`.
#[inline]
pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Shortest-arc angular interpolation in radians between `a` and `b` in O(1) time.
#[inline]
pub fn lerp_angle_f32(a: f32, b: f32, t: f32) -> f32 {
    if !a.is_finite() || !b.is_finite() || !t.is_finite() {
        return if a.is_finite() { a } else { 0.0 };
    }
    let raw_diff = b - a;
    if !raw_diff.is_finite() || abs_f32(raw_diff) > 8.0e6 {
        return a;
    }
    const INV_TAU: f32 = 1.0 / TAU;
    let k = ((raw_diff + PI) * INV_TAU) as i32;
    let mut diff = raw_diff - (k as f32) * TAU;
    if diff > PI {
        diff -= TAU;
    } else if diff < -PI {
        diff += TAU;
    }
    a + diff * t
}

/// Frame-rate-independent exponential smoothing (`lambda` = responsiveness, `dt` = frame delta secs).
#[inline]
pub fn damp_f32(current: f32, target: f32, lambda: f32, dt: f32) -> f32 {
    if lambda <= 0.0 || dt <= 0.0 {
        return current;
    }
    let alpha = 1.0 - exp_neg_f32(lambda * dt);
    lerp_f32(current, target, alpha)
}

/// Applies radial deadzone and smooth response curve (`exponent` in `1.0..=3.0`) to a 2D analog stick.
pub fn analog_curve_2d(stick: [f32; 2], deadzone: f32, exponent: f32) -> [f32; 2] {
    if !stick[0].is_finite() || !stick[1].is_finite() {
        return [0.0, 0.0];
    }
    let dz = deadzone.clamp(0.0, 0.95);
    let len = sqrt_f32(stick[0] * stick[0] + stick[1] * stick[1]);
    if !len.is_finite() || len <= dz || len <= 1e-6 {
        return [0.0, 0.0];
    }
    let norm = ((len - dz) / (1.0 - dz)).clamp(0.0, 1.0);
    let exp = exponent.clamp(1.0, 3.0);
    let shaped = if exp <= 2.0 {
        lerp_f32(norm, norm * norm, exp - 1.0)
    } else {
        let n2 = norm * norm;
        lerp_f32(n2, n2 * norm, exp - 2.0)
    };
    let scale = shaped / len;
    [stick[0] * scale, stick[1] * scale]
}
