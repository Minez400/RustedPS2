//! Pure-`f32` `#![no_std]` vector math, quasi-random R2 sampling, BRDFs, and ACES filmic tone mapping.

use core::f32::consts::TAU;

pub use ps2::raw::vu::trig::{abs_f32, cos_f32, sin_f32, sqrt_f32};

#[derive(Clone, Copy)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);

    #[inline(always)]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[inline(always)]
    pub const fn splat(v: f32) -> Self {
        Self { x: v, y: v, z: v }
    }

    #[inline(always)]
    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }

    #[inline(always)]
    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    #[inline(always)]
    pub fn mul(self, o: Self) -> Self {
        Self::new(self.x * o.x, self.y * o.y, self.z * o.z)
    }

    #[inline(always)]
    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }

    #[inline(always)]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    #[inline(always)]
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    #[inline(always)]
    pub fn len_sq(self) -> f32 {
        self.dot(self)
    }

    #[inline(always)]
    pub fn normalize(self) -> Self {
        let lsq = self.len_sq();
        if lsq <= 1e-12 {
            return Self::new(0.0, 1.0, 0.0);
        }
        self.scale(fast_inv_sqrt(lsq))
    }

    #[inline(always)]
    pub fn reflect(self, n: Self) -> Self {
        self.sub(n.scale(2.0 * self.dot(n)))
    }

    #[inline(always)]
    pub fn refract(self, n: Self, eta: f32) -> Option<Self> {
        let cos_theta = (-self.dot(n)).clamp(0.0, 1.0);
        let sin2_t = eta * eta * (1.0 - cos_theta * cos_theta);
        if sin2_t > 1.0 {
            return None;
        }
        let cos_t = sqrt_f32((1.0 - sin2_t).max(0.0));
        Some(self.scale(eta).add(n.scale(eta * cos_theta - cos_t)))
    }
}

/// Fast R5900 inverse square root (`0x5F37_5A86` + 2 Newton-Raphson iterations).
#[inline(always)]
pub fn fast_inv_sqrt(x: f32) -> f32 {
    if !x.is_finite() || x <= 0.0 {
        return 0.0;
    }
    let half = 0.5 * x;
    let i = 0x5F37_5A86u32.wrapping_sub(x.to_bits() >> 1);
    let mut y = f32::from_bits(i);
    y *= 1.5 - half * y * y;
    y *= 1.5 - half * y * y;
    y
}

#[inline(always)]
pub fn schlick_fresnel(cosine: f32, r0: f32) -> f32 {
    let m = (1.0 - cosine.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    let m2 = m * m;
    r0 + (1.0 - r0) * (m2 * m2 * m)
}

#[inline(always)]
pub fn clamp_vec(v: Vec3, max_lum: f32) -> Vec3 {
    Vec3::new(v.x.min(max_lum), v.y.min(max_lum), v.z.min(max_lum))
}

/// ACES Filmic curve (Krzysztof Narkowicz fit) preserving rich highlights & color saturation.
#[inline(always)]
pub fn aces_filmic(c: Vec3) -> Vec3 {
    let map = |x: f32| -> f32 {
        let x = x.max(0.0);
        let num = x * (2.51 * x + 0.03);
        let den = x * (2.43 * x + 0.59) + 0.14;
        (num / den).clamp(0.0, 1.0)
    };
    Vec3::new(map(c.x), map(c.y), map(c.z))
}

/// Builds an orthonormal tangent basis `(t, b)` around unit normal `n`.
#[inline(always)]
pub fn onb(n: Vec3) -> (Vec3, Vec3) {
    let up = if abs_f32(n.y) < 0.92 {
        Vec3::new(0.0, 1.0, 0.0)
    } else {
        Vec3::new(1.0, 0.0, 0.0)
    };
    let t = up.cross(n).normalize();
    let b = n.cross(t);
    (t, b)
}

/// Cosine-weighted hemisphere direction around unit normal `n` (`u1, u2 in [0, 1)`).
#[inline(always)]
pub fn cosine_hemisphere(n: Vec3, u1: f32, u2: f32) -> Vec3 {
    let r = sqrt_f32(u1.clamp(0.0, 1.0));
    let phi = TAU * u2;
    let x = r * cos_f32(phi);
    let y = r * sin_f32(phi);
    let z = sqrt_f32((1.0 - u1).max(0.0));
    let (t, b) = onb(n);
    t.scale(x).add(b.scale(y)).add(n.scale(z)).normalize()
}

/// Low-discrepancy R2 quasi-random sequence (`g = 1.32471795`) for low-noise convergence.
#[inline(always)]
pub fn r2_sample(n: u32) -> (f32, f32) {
    let k = (n.wrapping_add(1)) as f32;
    let ux = k * 0.754_877_6;
    let uy = k * 0.569_840_3;
    (ux - (ux as i32) as f32, uy - (uy as i32) as f32)
}

#[derive(Clone, Copy)]
pub struct FastRng {
    state: u32,
}

impl FastRng {
    #[inline(always)]
    pub const fn from_seed(seed: u32) -> Self {
        Self {
            state: if seed == 0 { 0x9E37_79B9 } else { seed },
        }
    }

    #[inline(always)]
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        x
    }

    #[inline(always)]
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    #[inline(always)]
    pub fn signed_f32(&mut self) -> f32 {
        self.next_f32() * 2.0 - 1.0
    }
}
