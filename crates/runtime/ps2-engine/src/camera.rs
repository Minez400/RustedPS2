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

    /// Computes a standard right-handed view matrix (`camera looks along -Z`).
    pub fn view_matrix(&self) -> Mat4 {
        let forward = self.target.sub3(self.position).normalize3();
        let right = forward.cross3(self.up).normalize3();
        let true_up = right.cross3(forward);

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
}
