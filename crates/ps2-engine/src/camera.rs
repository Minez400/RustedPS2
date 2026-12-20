//! Right-handed 3D camera with `look_at`, perspective projection, and frustum extraction.

use ps2_vu::math::{Frustum, Mat4, Vec4};

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub position: Vec4,
    pub target: Vec4,
    pub up: Vec4,
    pub fov_y_rad: f32,
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
}

impl Camera {
    pub const fn new(position: Vec4, target: Vec4, aspect: f32) -> Self {
        Self {
            position,
            target,
            up: Vec4::dir(0.0, 1.0, 0.0),
            fov_y_rad: core::f32::consts::FRAC_PI_3,
            aspect,
            near: 0.25,
            far: 200.0,
        }
    }

    /// Updates camera eye position and look-at target while keeping aspect/fov.
    #[inline]
    pub fn look_at(&mut self, pos: [f32; 3], target: [f32; 3]) {
        self.position = Vec4::point(pos[0], pos[1], pos[2]);
        self.target = Vec4::point(target[0], target[1], target[2]);
    }

    /// Computes a safe right vector from normalized `forward` and reference `up`,
    /// picking an orthogonal fallback when `forward` aligns with `up`.
    #[inline]
    pub(crate) fn safe_right(forward: Vec4, up: Vec4) -> Vec4 {
        let raw = forward.cross3(up);
        if raw.dot3(raw) > 1e-8 {
            return raw.normalize3();
        }
        let alt_up = if forward.z * forward.z < 0.81 {
            Vec4::dir(0.0, 0.0, 1.0)
        } else {
            Vec4::dir(1.0, 0.0, 0.0)
        };
        forward.cross3(alt_up).normalize3()
    }

    /// Computes a standard right-handed view matrix (`camera looks along -Z`).
    pub fn view_matrix(&self) -> Mat4 {
        let diff = self.target.sub3(self.position);
        let forward = if diff.dot3(diff) <= 1e-12 {
            Vec4::dir(0.0, 0.0, -1.0)
        } else {
            diff.normalize3()
        };
        let right = Self::safe_right(forward, self.up);
        let true_up = right.cross3(forward).normalize3();

        let tx = -right.dot3(self.position);
        let ty = -true_up.dot3(self.position);
        let tz = forward.dot3(self.position);

        Mat4 {
            cols: [
                Vec4::new(right.x, true_up.x, -forward.x, 0.0),
                Vec4::new(right.y, true_up.y, -forward.y, 0.0),
                Vec4::new(right.z, true_up.z, -forward.z, 0.0),
                Vec4::new(tx, ty, tz, 1.0),
            ],
        }
    }

    #[inline]
    pub fn projection_matrix(&self) -> Mat4 {
        Mat4::perspective(self.fov_y_rad, self.aspect, self.near, self.far)
    }

    #[inline]
    pub fn view_projection(&self) -> Mat4 {
        self.projection_matrix().mul_mat4(&self.view_matrix())
    }

    #[inline]
    pub fn frustum(&self) -> Frustum {
        Frustum::from_mvp(&self.view_projection())
    }

    /// Projects a world-space point into `[screen_x, screen_y, view_depth]` pixels.
    /// Returns `None` if the point lies behind the camera's near clip plane.
    pub fn project_point(&self, world_pos: [f32; 3], screen_w: f32, screen_h: f32) -> Option<[f32; 3]> {
        let clip = self
            .view_projection()
            .mul_vec4(Vec4::point(world_pos[0], world_pos[1], world_pos[2]));
        if !clip.w.is_finite() || clip.w < self.near.max(1e-4) {
            return None;
        }
        let inv_w = 1.0 / clip.w;
        let sx = (clip.x * inv_w * 0.5 + 0.5) * screen_w;
        let sy = (0.5 - clip.y * inv_w * 0.5) * screen_h;
        Some([sx, sy, clip.w])
    }
}
