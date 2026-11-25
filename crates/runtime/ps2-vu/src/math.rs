//! 16-byte aligned 3D vector, matrix, lighting, and frustum culling math for PlayStation 2 VU0/VU1.

use ps2_formats::{Qword, Rgba32};

use crate::trig::{cos_f32, sin_f32, sqrt_f32, tan_f32};

/// 16-byte aligned 4D vector matching a single VU0/VU1 `vf` register (`x, y, z, w`).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Vec4 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0, 0.0);

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    #[inline]
    pub const fn point(x: f32, y: f32, z: f32) -> Self {
        Self::new(x, y, z, 1.0)
    }

    #[inline]
    pub const fn dir(x: f32, y: f32, z: f32) -> Self {
        Self::new(x, y, z, 0.0)
    }

    #[inline]
    pub fn dot3(self, rhs: Self) -> f32 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }

    #[inline]
    pub fn cross3(self, rhs: Self) -> Self {
        Self::dir(
            self.y * rhs.z - self.z * rhs.y,
            self.z * rhs.x - self.x * rhs.z,
            self.x * rhs.y - self.y * rhs.x,
        )
    }

    #[inline]
    pub fn sub3(self, rhs: Self) -> Self {
        Self::dir(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }

    #[inline]
    pub fn normalize3(self) -> Self {
        let len_sq = self.dot3(self);
        if len_sq <= 1e-12 {
            return Self::dir(0.0, 1.0, 0.0);
        }
        let inv = 1.0 / sqrt_f32(len_sq);
        Self::dir(self.x * inv, self.y * inv, self.z * inv)
    }

    #[inline]
    pub fn to_qword(self) -> Qword {
        Qword::from_u32_quad(
            self.x.to_bits(),
            self.y.to_bits(),
            self.z.to_bits(),
            self.w.to_bits(),
        )
    }
}

/// Column-major 4x4 matrix aligned to 16 bytes (64 bytes = 4 VU1 quadwords).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4 {
    pub cols: [Vec4; 4],
}

impl Mat4 {
    pub const IDENTITY: Self = Self {
        cols: [
            Vec4::new(1.0, 0.0, 0.0, 0.0),
            Vec4::new(0.0, 1.0, 0.0, 0.0),
            Vec4::new(0.0, 0.0, 1.0, 0.0),
            Vec4::new(0.0, 0.0, 0.0, 1.0),
        ],
    };

    #[inline]
    pub const fn translation(x: f32, y: f32, z: f32) -> Self {
        Self {
            cols: [
                Vec4::new(1.0, 0.0, 0.0, 0.0),
                Vec4::new(0.0, 1.0, 0.0, 0.0),
                Vec4::new(0.0, 0.0, 1.0, 0.0),
                Vec4::new(x, y, z, 1.0),
            ],
        }
    }

    #[inline]
    pub fn rotation_x(angle: f32) -> Self {
        let (s, c) = (sin_f32(angle), cos_f32(angle));
        Self {
            cols: [
                Vec4::new(1.0, 0.0, 0.0, 0.0),
                Vec4::new(0.0, c, s, 0.0),
                Vec4::new(0.0, -s, c, 0.0),
                Vec4::new(0.0, 0.0, 0.0, 1.0),
            ],
        }
    }

    #[inline]
    pub fn rotation_y(angle: f32) -> Self {
        let (s, c) = (sin_f32(angle), cos_f32(angle));
        Self {
            cols: [
                Vec4::new(c, 0.0, -s, 0.0),
                Vec4::new(0.0, 1.0, 0.0, 0.0),
                Vec4::new(s, 0.0, c, 0.0),
                Vec4::new(0.0, 0.0, 0.0, 1.0),
            ],
        }
    }

    #[inline]
    pub fn rotation_z(angle: f32) -> Self {
        let (s, c) = (sin_f32(angle), cos_f32(angle));
        Self {
            cols: [
                Vec4::new(c, s, 0.0, 0.0),
                Vec4::new(-s, c, 0.0, 0.0),
                Vec4::new(0.0, 0.0, 1.0, 0.0),
                Vec4::new(0.0, 0.0, 0.0, 1.0),
            ],
        }
    }

    /// Right-handed OpenGL-style perspective projection matrix (`z_ndc in [-1, 1]`).
    pub fn perspective(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Self {
        let f = 1.0 / tan_f32(fov_y_rad * 0.5);
        let inv_nf = 1.0 / (near - far);
        Self {
            cols: [
                Vec4::new(f / aspect, 0.0, 0.0, 0.0),
                Vec4::new(0.0, f, 0.0, 0.0),
                Vec4::new(0.0, 0.0, (far + near) * inv_nf, -1.0),
                Vec4::new(0.0, 0.0, (2.0 * far * near) * inv_nf, 0.0),
            ],
        }
    }

    #[inline]
    pub fn mul_vec4(&self, v: Vec4) -> Vec4 {
        let c = &self.cols;
        Vec4::new(
            c[0].x * v.x + c[1].x * v.y + c[2].x * v.z + c[3].x * v.w,
            c[0].y * v.x + c[1].y * v.y + c[2].y * v.z + c[3].y * v.w,
            c[0].z * v.x + c[1].z * v.y + c[2].z * v.z + c[3].z * v.w,
            c[0].w * v.x + c[1].w * v.y + c[2].w * v.z + c[3].w * v.w,
        )
    }

    #[inline]
    pub fn mul_mat4(&self, rhs: &Self) -> Self {
        Self {
            cols: [
                self.mul_vec4(rhs.cols[0]),
                self.mul_vec4(rhs.cols[1]),
                self.mul_vec4(rhs.cols[2]),
                self.mul_vec4(rhs.cols[3]),
            ],
        }
    }

    #[inline]
    pub fn row(&self, r: usize) -> Vec4 {
        match r {
            0 => Vec4::new(self.cols[0].x, self.cols[1].x, self.cols[2].x, self.cols[3].x),
            1 => Vec4::new(self.cols[0].y, self.cols[1].y, self.cols[2].y, self.cols[3].y),
            2 => Vec4::new(self.cols[0].z, self.cols[1].z, self.cols[2].z, self.cols[3].z),
            _ => Vec4::new(self.cols[0].w, self.cols[1].w, self.cols[2].w, self.cols[3].w),
        }
    }
}

/// Six normalized view-frustum planes extracted from an MVP matrix (Gribb-Hartmann method).
#[derive(Clone, Copy, Debug)]
pub struct Frustum {
    planes: [Vec4; 6],
}

impl Frustum {
    fn normalize_plane(p: Vec4) -> Vec4 {
        let len = sqrt_f32(p.x * p.x + p.y * p.y + p.z * p.z);
        if len <= 1e-12 {
            return p;
        }
        let inv = 1.0 / len;
        Vec4::new(p.x * inv, p.y * inv, p.z * inv, p.w * inv)
    }

    pub fn from_mvp(mvp: &Mat4) -> Self {
        let r0 = mvp.row(0);
        let r1 = mvp.row(1);
        let r2 = mvp.row(2);
        let r3 = mvp.row(3);

        let add = |a: Vec4, b: Vec4| Vec4::new(a.x + b.x, a.y + b.y, a.z + b.z, a.w + b.w);
        let sub = |a: Vec4, b: Vec4| Vec4::new(a.x - b.x, a.y - b.y, a.z - b.z, a.w - b.w);

        Self {
            planes: [
                Self::normalize_plane(add(r3, r0)), // Left
                Self::normalize_plane(sub(r3, r0)), // Right
                Self::normalize_plane(add(r3, r1)), // Bottom
                Self::normalize_plane(sub(r3, r1)), // Top
                Self::normalize_plane(add(r3, r2)), // Near
                Self::normalize_plane(sub(r3, r2)), // Far
            ],
        }
    }

    #[inline]
    pub fn intersects_sphere(&self, center: Vec4, radius: f32) -> bool {
        let mut i = 0;
        while i < 6 {
            let p = self.planes[i];
            let dist = p.x * center.x + p.y * center.y + p.z * center.z + p.w;
            if dist < -radius {
                return false;
            }
            i += 1;
        }
        true
    }
}

/// Evaluates directional + ambient Gouraud shading into GS `RGBA` (note: GS texture modulate `0x80` = 1.0).
#[inline]
pub fn directional_gouraud_color(
    normal: Vec4,
    light_dir: Vec4,
    ambient: f32,
    base_rgb: [u8; 3],
) -> Rgba32 {
    let ndotl = normal.dot3(light_dir);
    let diff = if ndotl > 0.0 { ndotl } else { 0.0 };
    let mut intensity = ambient + diff * (1.0 - ambient);
    if intensity > 1.0 {
        intensity = 1.0;
    }
    Rgba32::new(
        (base_rgb[0] as f32 * intensity) as u8,
        (base_rgb[1] as f32 * intensity) as u8,
        (base_rgb[2] as f32 * intensity) as u8,
        0x80,
    )
}
