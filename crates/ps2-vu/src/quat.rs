//! Unit quaternion `(w, x, y, z)` for smooth `#![no_std]` 3D rotations without gimbal lock.

use core::ops::Mul;

use crate::math::{Mat4, Vec4};
use crate::trig::{abs_f32, rsqrt_f32};
use crate::vec3::Vec3;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub w: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Self = Self {
        w: 1.0,
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    #[inline]
    pub const fn new(w: f32, x: f32, y: f32, z: f32) -> Self {
        Self { w, x, y, z }
    }

    pub fn from_axis_angle(axis: Vec3, angle_rad: f32) -> Self {
        let a = axis.normalize();
        if a.length_sq() <= 1e-12 {
            return Self::IDENTITY;
        }
        let half = angle_rad * 0.5;
        let (s, c) = crate::trig::sin_cos_f32(half);
        Self {
            w: c,
            x: a.x * s,
            y: a.y * s,
            z: a.z * s,
        }
        .normalize()
    }

    /// Builds a quaternion from Y-X-Z Euler angles `[rx, ry, rz]` matching `Mat4::from_trs_euler`.
    #[inline]
    pub fn from_euler(rx: f32, ry: f32, rz: f32) -> Self {
        let (hx, hy, hz) = (rx * 0.5, ry * 0.5, rz * 0.5);
        let (sx, cx) = crate::trig::sin_cos_f32(hx);
        let (sy, cy) = crate::trig::sin_cos_f32(hy);
        let (sz, cz) = crate::trig::sin_cos_f32(hz);
        // Direct Y * X * Z composition (eliminates 3 axis-angle builds and 4 normalizations).
        Self {
            w: cy * cx * cz + sy * sx * sz,
            x: cy * sx * cz + sy * cx * sz,
            y: sy * cx * cz - cy * sx * sz,
            z: cy * cx * sz - sy * sx * cz,
        }
    }

    #[inline]
    pub fn normalize(self) -> Self {
        if !self.w.is_finite() || !self.x.is_finite() || !self.y.is_finite() || !self.z.is_finite()
        {
            return Self::IDENTITY;
        }
        let len_sq = self.w * self.w + self.x * self.x + self.y * self.y + self.z * self.z;
        if len_sq > 1e-30 && len_sq < 1e30 && len_sq.is_finite() {
            let inv = rsqrt_f32(len_sq);
            return Self::new(self.w * inv, self.x * inv, self.y * inv, self.z * inv);
        }
        let m = abs_f32(self.w)
            .max(abs_f32(self.x))
            .max(abs_f32(self.y))
            .max(abs_f32(self.z));
        if m <= 1e-30 {
            return Self::IDENTITY;
        }
        let inv_m = 1.0 / m;
        let sw = self.w * inv_m;
        let sx = self.x * inv_m;
        let sy = self.y * inv_m;
        let sz = self.z * inv_m;
        let inv = rsqrt_f32(sw * sw + sx * sx + sy * sy + sz * sz);
        Self::new(sw * inv, sx * inv, sy * inv, sz * inv)
    }

    #[inline]
    pub fn conjugate(self) -> Self {
        Self::new(self.w, -self.x, -self.y, -self.z)
    }

    /// Converts this unit quaternion to a column-major 4x4 rotation matrix.
    pub fn to_mat4(self) -> Mat4 {
        let q = self.normalize();
        let xx = q.x * q.x;
        let yy = q.y * q.y;
        let zz = q.z * q.z;
        let xy = q.x * q.y;
        let xz = q.x * q.z;
        let yz = q.y * q.z;
        let wx = q.w * q.x;
        let wy = q.w * q.y;
        let wz = q.w * q.z;
        Mat4 {
            cols: [
                Vec4::new(1.0 - 2.0 * (yy + zz), 2.0 * (xy + wz), 2.0 * (xz - wy), 0.0),
                Vec4::new(2.0 * (xy - wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz + wx), 0.0),
                Vec4::new(2.0 * (xz + wy), 2.0 * (yz - wx), 1.0 - 2.0 * (xx + yy), 0.0),
                Vec4::new(0.0, 0.0, 0.0, 1.0),
            ],
        }
    }

    /// Rotates a 3D vector via `q * (0, v) * conj(q)`.
    #[inline]
    pub fn rotate_vec3(self, v: Vec3) -> Vec3 {
        let qv = Vec3::new(self.x, self.y, self.z);
        let t = qv.cross(v) * 2.0;
        v + t * self.w + qv.cross(t)
    }

    /// Rotates a `Vec4` direction preserving `w = 0.0`.
    #[inline]
    pub fn rotate_vec4(self, v: Vec4) -> Vec4 {
        let r = self.rotate_vec3(Vec3::new(v.x, v.y, v.z));
        Vec4::dir(r.x, r.y, r.z)
    }

    /// Normalized linear interpolation (shortest-path quaternion blend for game loops).
    pub fn nlerp(self, mut rhs: Self, t: f32) -> Self {
        let dot = self.w * rhs.w + self.x * rhs.x + self.y * rhs.y + self.z * rhs.z;
        if dot < 0.0 {
            rhs = Self::new(-rhs.w, -rhs.x, -rhs.y, -rhs.z);
        }
        let k = t.clamp(0.0, 1.0);
        Self::new(
            self.w + (rhs.w - self.w) * k,
            self.x + (rhs.x - self.x) * k,
            self.y + (rhs.y - self.y) * k,
            self.z + (rhs.z - self.z) * k,
        )
        .normalize()
    }
}

impl Mul for Quat {
    type Output = Self;
    #[inline]
    fn mul(self, rhs: Self) -> Self {
        Self::new(
            self.w * rhs.w - self.x * rhs.x - self.y * rhs.y - self.z * rhs.z,
            self.w * rhs.x + self.x * rhs.w + self.y * rhs.z - self.z * rhs.y,
            self.w * rhs.y - self.x * rhs.z + self.y * rhs.w + self.z * rhs.x,
            self.w * rhs.z + self.x * rhs.y - self.y * rhs.x + self.z * rhs.w,
        )
    }
}
