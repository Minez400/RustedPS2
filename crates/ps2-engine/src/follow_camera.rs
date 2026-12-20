//! Third-person spring-damped `FollowCamera` with raycast wall-avoidance and dynamic FOV.

use ps2_vu::trig::{cos_f32, damp_f32, exp_neg_f32, lerp_angle_f32, sin_f32, sqrt_f32};

use crate::camera::Camera;
use crate::ecs::{EntityId, World};
use crate::physics::raycast_world;

/// Smooth third-person follow camera layered cleanly over [`Camera`] + [`raycast_world`].
#[derive(Clone, Copy, Debug)]
pub struct FollowCamera {
    pub offset: [f32; 3],
    pub look_offset: [f32; 3],
    pub pos_damping: f32,
    pub rot_damping: f32,
    pub fov_damping: f32,
    pub min_wall_dist: f32,
    pub wall_margin: f32,
    pub wall_layer_mask: u8,
    pub cur_pos: [f32; 3],
    pub cur_yaw: f32,
    pub cur_fov_deg: f32,
    pub target_fov_deg: f32,
    initialized: bool,
}

impl FollowCamera {
    pub const fn new(offset: [f32; 3]) -> Self {
        Self {
            offset,
            look_offset: [0.0, 0.8, 0.0],
            pos_damping: 8.5,
            rot_damping: 10.0,
            fov_damping: 7.0,
            min_wall_dist: 1.0,
            wall_margin: 0.28,
            wall_layer_mask: 0xFF,
            cur_pos: offset,
            cur_yaw: 0.0,
            cur_fov_deg: 60.0,
            target_fov_deg: 60.0,
            initialized: false,
        }
    }

    #[inline]
    pub const fn with_damping(mut self, pos_speed: f32, rot_speed: f32) -> Self {
        self.pos_damping = pos_speed;
        self.rot_damping = rot_speed;
        self
    }

    #[inline]
    pub const fn with_look_offset(mut self, look_offset: [f32; 3]) -> Self {
        self.look_offset = look_offset;
        self
    }

    #[inline]
    pub fn set_fov_target(&mut self, fov_deg: f32) {
        self.target_fov_deg = fov_deg.clamp(20.0, 110.0);
    }

    /// Teleports the camera directly behind `target_pos` at `target_yaw` without damping lag.
    pub fn snap(&mut self, target_pos: [f32; 3], target_yaw: f32) {
        self.cur_yaw = target_yaw;
        self.cur_pos = self.desired_eye(target_pos, target_yaw);
        self.initialized = true;
    }

    #[inline]
    fn desired_eye(&self, target_pos: [f32; 3], yaw: f32) -> [f32; 3] {
        let cy = cos_f32(yaw);
        let sy = sin_f32(yaw);
        let rx = self.offset[0] * cy + self.offset[2] * sy;
        let rz = -self.offset[0] * sy + self.offset[2] * cy;
        [
            target_pos[0] + rx,
            target_pos[1] + self.offset[1],
            target_pos[2] + rz,
        ]
    }

    /// Advances the spring camera for one frame and updates `cam`.
    #[allow(clippy::too_many_arguments)]
    pub fn step<const MAX: usize>(
        &mut self,
        world: &World<MAX>,
        cam: &mut Camera,
        target_pos: [f32; 3],
        target_yaw: f32,
        dt: f32,
        avoid_walls: bool,
        ignore_entity: Option<EntityId>,
    ) {
        let dt_safe = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let first_frame = !self.initialized;
        if first_frame {
            self.snap(target_pos, target_yaw);
        } else {
            let yaw_alpha = 1.0 - exp_neg_f32(self.rot_damping * dt_safe);
            self.cur_yaw = lerp_angle_f32(self.cur_yaw, target_yaw, yaw_alpha);
        }

        let look_at = [
            target_pos[0] + self.look_offset[0],
            target_pos[1] + self.look_offset[1],
            target_pos[2] + self.look_offset[2],
        ];
        let mut goal = self.desired_eye(target_pos, self.cur_yaw);

        if avoid_walls {
            let dx = goal[0] - look_at[0];
            let dy = goal[1] - look_at[1];
            let dz = goal[2] - look_at[2];
            let dist = sqrt_f32(dx * dx + dy * dy + dz * dz);
            if dist > 1e-4 {
                let dir = [dx / dist, dy / dist, dz / dist];
                let mut wall_hit = raycast_world(
                    world,
                    look_at,
                    dir,
                    dist,
                    self.wall_layer_mask,
                    ignore_entity,
                );
                // If `look_at` starts inside a collider (e.g. the followed entity when `ignore_entity`
                // is `None`), skip that self-overlapping collider once so real walls still get checked.
                if let Some(h) = wall_hit {
                    if h.distance <= 1e-4 && ignore_entity.is_none() {
                        wall_hit = raycast_world(
                            world,
                            look_at,
                            dir,
                            dist,
                            self.wall_layer_mask,
                            Some(h.entity),
                        );
                    }
                }
                if let Some(hit) = wall_hit {
                    let safe_margin = self.wall_margin.max(cam.near + 0.08);
                    let clamped = if hit.distance <= 1e-4 {
                        0.05f32.min(dist)
                    } else {
                        let max_in_front =
                            (hit.distance - cam.near.min(hit.distance * 0.25)).max(hit.distance * 0.5);
                        let floor_dist = self.min_wall_dist.min(max_in_front);
                        (hit.distance - safe_margin).max(floor_dist).min(max_in_front)
                    };
                    goal = [
                        look_at[0] + dir[0] * clamped,
                        look_at[1] + dir[1] * clamped,
                        look_at[2] + dir[2] * clamped,
                    ];
                }
            }
        }

        self.cur_pos = if first_frame {
            goal
        } else {
            [
                damp_f32(self.cur_pos[0], goal[0], self.pos_damping, dt_safe),
                damp_f32(self.cur_pos[1], goal[1], self.pos_damping, dt_safe),
                damp_f32(self.cur_pos[2], goal[2], self.pos_damping, dt_safe),
            ]
        };
        self.cur_fov_deg = damp_f32(self.cur_fov_deg, self.target_fov_deg, self.fov_damping, dt_safe);
        cam.fov_y_rad = self.cur_fov_deg.to_radians().clamp(0.15, 2.4);
        cam.look_at(self.cur_pos, look_at);
    }
}
