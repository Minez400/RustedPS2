//! Camera orbit, turn, pan, dolly, zoom, and snapshot controls (`#![no_std]`).

use ps2_vu::math::Vec4;
use ps2_vu::trig::sqrt_f32;
use ps2_vu::vec::{Quat, Vec3};

use crate::camera::Camera;

#[derive(Clone, Copy, Debug)]
pub struct CameraSnapshot {
    pub position: Vec4,
    pub target: Vec4,
    pub up: Vec4,
    pub fov_y_rad: f32,
    pub near: f32,
    pub far: f32,
}

#[inline]
fn quat_from_vec4(axis: Vec4, angle: f32) -> Quat {
    Quat::from_axis_angle(Vec3::new(axis.x, axis.y, axis.z), angle)
}

pub trait CameraCtrl {
    fn snapshot(&self) -> CameraSnapshot;
    fn restore(&mut self, state: CameraSnapshot);
    fn set_view(&mut self, fov_y_deg: f32, near: f32, far: f32);
    fn orbit(&mut self, yaw_rad: f32, pitch_rad: f32);
    fn turn(&mut self, yaw_rad: f32, pitch_rad: f32);
    fn pan(&mut self, right_dx: f32, up_dy: f32);
    fn dolly(&mut self, dist: f32);
    fn zoom(&mut self, dist: f32);
}

impl CameraCtrl for Camera {
    fn snapshot(&self) -> CameraSnapshot {
        CameraSnapshot {
            position: self.position,
            target: self.target,
            up: self.up,
            fov_y_rad: self.fov_y_rad,
            near: self.near,
            far: self.far,
        }
    }

    fn restore(&mut self, state: CameraSnapshot) {
        self.position = state.position;
        self.target = state.target;
        self.up = state.up;
        self.fov_y_rad = state.fov_y_rad;
        self.near = state.near;
        self.far = state.far;
    }

    fn set_view(&mut self, fov_y_deg: f32, near: f32, far: f32) {
        self.fov_y_rad = fov_y_deg.to_radians().clamp(0.1, 2.8);
        self.near = near.max(0.01);
        self.far = far.max(self.near + 1.0);
    }

    fn orbit(&mut self, yaw_rad: f32, pitch_rad: f32) {
        let mut dir = self.target.sub3(self.position);
        let up_axis = if self.up.dot3(self.up) > 1e-12 {
            self.up.normalize3()
        } else {
            Vec4::dir(0.0, 1.0, 0.0)
        };
        let qy = quat_from_vec4(up_axis, yaw_rad);
        dir = qy.rotate_vec4(dir);
        let pole_eps = 1e-6 * dir.dot3(dir).max(1e-8);
        let cross = dir.cross3(up_axis);
        let right = if cross.dot3(cross) > pole_eps {
            cross.normalize3()
        } else {
            Vec4::dir(1.0, 0.0, 0.0)
        };
        let qp = quat_from_vec4(right, -pitch_rad);
        let candidate = qp.rotate_vec4(dir);
        let cand_cross = candidate.cross3(up_axis);
        let new_up = right.cross3(candidate);
        if cand_cross.dot3(cand_cross) > pole_eps && new_up.dot3(up_axis) > 0.0 {
            dir = candidate;
        }
        self.position = Vec4::point(
            self.target.x - dir.x,
            self.target.y - dir.y,
            self.target.z - dir.z,
        );
    }

    fn turn(&mut self, yaw_rad: f32, pitch_rad: f32) {
        let mut dir = self.target.sub3(self.position);
        let up_axis = if self.up.dot3(self.up) > 1e-12 {
            self.up.normalize3()
        } else {
            Vec4::dir(0.0, 1.0, 0.0)
        };
        let qy = quat_from_vec4(up_axis, yaw_rad);
        dir = qy.rotate_vec4(dir);
        let pole_eps = 1e-6 * dir.dot3(dir).max(1e-8);
        let cross = dir.cross3(up_axis);
        let right = if cross.dot3(cross) > pole_eps {
            cross.normalize3()
        } else {
            Vec4::dir(1.0, 0.0, 0.0)
        };
        let qp = quat_from_vec4(right, pitch_rad);
        let candidate = qp.rotate_vec4(dir);
        let cand_cross = candidate.cross3(up_axis);
        let new_up = right.cross3(candidate);
        if cand_cross.dot3(cand_cross) > pole_eps && new_up.dot3(up_axis) > 0.0 {
            dir = candidate;
        }
        self.target = Vec4::point(
            self.position.x + dir.x,
            self.position.y + dir.y,
            self.position.z + dir.z,
        );
    }

    fn pan(&mut self, right_dx: f32, up_dy: f32) {
        let diff = self.target.sub3(self.position);
        let forward = if diff.dot3(diff) <= 1e-12 {
            Vec4::dir(0.0, 0.0, -1.0)
        } else {
            diff.normalize3()
        };
        let right = Camera::safe_right(forward, self.up);
        let local_up = right.cross3(forward).normalize3();
        let dx = right.x * right_dx + local_up.x * up_dy;
        let dy = right.y * right_dx + local_up.y * up_dy;
        let dz = right.z * right_dx + local_up.z * up_dy;
        self.position.x += dx;
        self.position.y += dy;
        self.position.z += dz;
        self.target.x += dx;
        self.target.y += dy;
        self.target.z += dz;
    }

    fn dolly(&mut self, dist: f32) {
        let diff = self.target.sub3(self.position);
        let forward = if diff.dot3(diff) <= 1e-12 {
            Vec4::dir(0.0, 0.0, -1.0)
        } else {
            diff.normalize3()
        };
        let dx = forward.x * dist;
        let dy = forward.y * dist;
        let dz = forward.z * dist;
        self.position.x += dx;
        self.position.y += dy;
        self.position.z += dz;
        self.target.x += dx;
        self.target.y += dy;
        self.target.z += dz;
    }

    fn zoom(&mut self, dist: f32) {
        let delta = self.target.sub3(self.position);
        let actual_dist = sqrt_f32(delta.dot3(delta));
        if actual_dist <= 1e-4 {
            return;
        }
        let max_forward = (actual_dist - 0.01).max(0.0);
        let move_dist = dist.min(max_forward);
        let forward = delta.normalize3();
        self.position.x += forward.x * move_dist;
        self.position.y += forward.y * move_dist;
        self.position.z += forward.z * move_dist;
    }
}
