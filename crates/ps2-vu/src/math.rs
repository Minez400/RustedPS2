//! 16-byte aligned 3D vector, matrix, lighting, and frustum culling math for PlayStation 2 VU0/VU1.

use ps2_formats::{Qword, Rgba32};

use crate::trig::{abs_f32, rsqrt_f32, sin_cos_f32, sqrt_f32, tan_f32};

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
        if !self.x.is_finite() || !self.y.is_finite() || !self.z.is_finite() {
            return Self::dir(0.0, 1.0, 0.0);
        }
        let mut v = self;
        let mut len_sq = v.dot3(v);
        if !len_sq.is_finite() {
            // Rescale huge coordinates so dot product stays within f32 finite range.
            v = Self::dir(v.x * 1e-18, v.y * 1e-18, v.z * 1e-18);
            len_sq = v.dot3(v);
        }
        if !len_sq.is_finite() || len_sq <= 1e-12 {
            return Self::dir(0.0, 1.0, 0.0);
        }
        let inv = rsqrt_f32(len_sq);
        Self::dir(v.x * inv, v.y * inv, v.z * inv)
    }

    #[inline]
    pub const fn xyz(self) -> crate::vec3::Vec3 {
        crate::vec3::Vec3::new(self.x, self.y, self.z)
    }

    #[inline]
    pub const fn from_vec3(v: crate::vec3::Vec3, w: f32) -> Self {
        Self::new(v.x, v.y, v.z, w)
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
        let (s, c) = sin_cos_f32(angle);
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
        let (s, c) = sin_cos_f32(angle);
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
        let (s, c) = sin_cos_f32(angle);
        Self {
            cols: [
                Vec4::new(c, s, 0.0, 0.0),
                Vec4::new(-s, c, 0.0, 0.0),
                Vec4::new(0.0, 0.0, 1.0, 0.0),
                Vec4::new(0.0, 0.0, 0.0, 1.0),
            ],
        }
    }

    /// Direct `T * Ry(rot[1]) * Rx(rot[0]) * Rz(rot[2]) * S` matrix composition (~24 FP ops vs ~450 for 4× `mul_mat4`).
    #[inline]
    pub fn from_trs_euler(pos: [f32; 3], rot: [f32; 3], scale: [f32; 3]) -> Self {
        let (sx, cx) = sin_cos_f32(rot[0]);
        let (sy, cy) = sin_cos_f32(rot[1]);
        let (sz, cz) = sin_cos_f32(rot[2]);
        let (kx, ky, kz) = (scale[0], scale[1], scale[2]);

        let c0x = cy * cz + sy * sx * sz;
        let c0y = cx * sz;
        let c0z = -sy * cz + cy * sx * sz;

        let c1x = -cy * sz + sy * sx * cz;
        let c1y = cx * cz;
        let c1z = sy * sz + cy * sx * cz;

        let c2x = sy * cx;
        let c2y = -sx;
        let c2z = cy * cx;

        Self {
            cols: [
                Vec4::new(c0x * kx, c0y * kx, c0z * kx, 0.0),
                Vec4::new(c1x * ky, c1y * ky, c1z * ky, 0.0),
                Vec4::new(c2x * kz, c2y * kz, c2z * kz, 0.0),
                Vec4::new(pos[0], pos[1], pos[2], 1.0),
            ],
        }
    }

    /// Right-handed OpenGL-style perspective projection matrix (`z_ndc in [-1, 1]`).
    /// Guards degenerate `fov`, `aspect`, or `near == far` inputs to avoid `Inf`/`NaN`.
    pub fn perspective(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Self {
        let safe_fov = if fov_y_rad.is_finite() {
            fov_y_rad.clamp(0.01, core::f32::consts::PI - 0.01)
        } else {
            core::f32::consts::FRAC_PI_3
        };
        let safe_aspect = if aspect.is_finite() && abs_f32(aspect) > 1e-4 {
            aspect
        } else {
            4.0 / 3.0
        };
        let safe_near = if near.is_finite() && near > 1e-5 { near } else { 0.1 };
        let safe_far = if far.is_finite() && far > safe_near + 1e-4 {
            far
        } else {
            safe_near + 100.0
        };
        let f = 1.0 / tan_f32(safe_fov * 0.5);
        let inv_nf = 1.0 / (safe_near - safe_far);
        Self {
            cols: [
                Vec4::new(f / safe_aspect, 0.0, 0.0, 0.0),
                Vec4::new(0.0, f, 0.0, 0.0),
                Vec4::new(0.0, 0.0, (safe_far + safe_near) * inv_nf, -1.0),
                Vec4::new(0.0, 0.0, (2.0 * safe_far * safe_near) * inv_nf, 0.0),
            ],
        }
    }

    /// Precomputes the sign-adjusted 3x3 cofactor columns `[c0, c1, c2]` for transforming many
    /// surface normals under non-uniform scaling without recomputing cross products per vertex.
    #[inline]
    pub fn normal_matrix(&self) -> [Vec4; 3] {
        let c0 = self.cols[1].cross3(self.cols[2]);
        let c1 = self.cols[2].cross3(self.cols[0]);
        let c2 = self.cols[0].cross3(self.cols[1]);
        let det = self.cols[0].dot3(c0);
        if det < 0.0 {
            [
                Vec4::dir(-c0.x, -c0.y, -c0.z),
                Vec4::dir(-c1.x, -c1.y, -c1.z),
                Vec4::dir(-c2.x, -c2.y, -c2.z),
            ]
        } else {
            [c0, c1, c2]
        }
    }

    /// Transforms a 3D surface normal using precomputed [`Self::normal_matrix`] columns.
    #[inline]
    pub fn apply_normal_matrix(nm: &[Vec4; 3], normal: Vec4) -> Vec4 {
        let nx = nm[0].x * normal.x + nm[1].x * normal.y + nm[2].x * normal.z;
        let ny = nm[0].y * normal.x + nm[1].y * normal.y + nm[2].y * normal.z;
        let nz = nm[0].z * normal.x + nm[1].z * normal.y + nm[2].z * normal.z;
        let len_sq = nx * nx + ny * ny + nz * nz;
        if len_sq > 1e-30 && len_sq < 1e30 && len_sq.is_finite() {
            let inv = rsqrt_f32(len_sq);
            return Vec4::dir(nx * inv, ny * inv, nz * inv);
        }
        let max_c = abs_f32(nx).max(abs_f32(ny)).max(abs_f32(nz));
        if max_c <= 1e-30 || !max_c.is_finite() {
            return Vec4::dir(0.0, 1.0, 0.0);
        }
        let inv_m = 1.0 / max_c;
        Vec4::dir(nx * inv_m, ny * inv_m, nz * inv_m).normalize3()
    }

    /// Transforms a 3D surface normal using the cofactor / inverse-transpose 3x3 matrix
    /// so lighting stays perpendicular under non-uniform scaling.
    #[inline]
    pub fn transform_normal3(&self, normal: Vec4) -> Vec4 {
        let nm = self.normal_matrix();
        Self::apply_normal_matrix(&nm, normal)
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
        if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() || !p.w.is_finite() {
            return p;
        }
        let len_sq = p.x * p.x + p.y * p.y + p.z * p.z;
        if !len_sq.is_finite() {
            let s = 1e-18;
            let len = sqrt_f32((p.x * s) * (p.x * s) + (p.y * s) * (p.y * s) + (p.z * s) * (p.z * s));
            if len <= 1e-12 {
                return p;
            }
            let inv = s / len;
            return Vec4::new(p.x * inv, p.y * inv, p.z * inv, p.w * inv);
        }
        if len_sq <= 1e-24 {
            return p;
        }
        let inv = rsqrt_f32(len_sq);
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
    let amb = if ambient.is_finite() {
        ambient.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let ndotl = normal.dot3(light_dir);
    let diff = if ndotl > 0.0 { ndotl } else { 0.0 };
    let intensity = (amb + diff * (1.0 - amb)).clamp(0.0, 1.0);
    Rgba32::new(
        (base_rgb[0] as f32 * intensity) as u8,
        (base_rgb[1] as f32 * intensity) as u8,
        (base_rgb[2] as f32 * intensity) as u8,
        0x80,
    )
}
