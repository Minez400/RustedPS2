//! Fisica 3D AABB firme com ledge-forgiveness, plataformas moveis/quebradicas/trampolim e squash-and-stretch.

use ps2::prelude::*;

use crate::levels::{PlatformKind, MAX_PLATFORMS};

pub const PLAYER_HALF: f32 = 0.42;
pub const GRAVITY: f32 = 27.0;
pub const MAX_FALL_SPEED: f32 = 23.0;
pub const MAX_MOVE_SPEED: f32 = 6.7;
pub const GROUND_ACCEL: f32 = 54.0;
pub const GROUND_FRICTION: f32 = 64.0;
pub const TURN_BOOST: f32 = 2.05;
pub const AIR_ACCEL: f32 = 29.0;
pub const AIR_DRAG: f32 = 12.0;
pub const JUMP_VEL: f32 = 10.7;
pub const DOUBLE_JUMP_VEL: f32 = 9.5;
pub const BOUNCE_VEL: f32 = 17.2;
pub const DASH_SPEED: f32 = 14.5;
pub const DASH_DURATION: f32 = 0.16;
pub const DASH_COOLDOWN: f32 = 0.82;
pub const COYOTE_TIME: f32 = 0.13;
pub const JUMP_BUFFER_TIME: f32 = 0.13;
pub const CRUMBLE_HOLD_SECS: f32 = 0.65;
pub const CRUMBLE_RESPAWN_SECS: f32 = 2.4;
const LEDGE_STEP_TOLERANCE: f32 = 0.08;

#[derive(Clone, Copy)]
pub struct Platform {
    pub id: EntityId,
    pub active: bool,
    pub base_pos: [f32; 3],
    pub pos: [f32; 3],
    pub delta: [f32; 3],
    pub half: f32,
    pub kind: PlatformKind,
    pub is_goal_pad: bool,
    pub move_axis: [f32; 3],
    pub move_amp: f32,
    pub move_speed: f32,
    pub move_phase: f32,
    pub color: Rgba32,
    pub lit_checkpoint: bool,
    pub crumble_state: u8,
    pub crumble_timer: f32,
}

impl Platform {
    pub fn empty(id: EntityId) -> Self {
        Self {
            id,
            active: false,
            base_pos: [0.0; 3],
            pos: [0.0; 3],
            delta: [0.0; 3],
            half: 1.0,
            kind: PlatformKind::Solid,
            is_goal_pad: false,
            move_axis: [0.0; 3],
            move_amp: 0.0,
            move_speed: 0.0,
            move_phase: 0.0,
            color: WHITE,
            lit_checkpoint: false,
            crumble_state: 0,
            crumble_timer: 0.0,
        }
    }

    #[inline]
    pub fn is_collidable(&self) -> bool {
        self.active && self.crumble_state != 2
    }
    #[inline]
    pub fn min_x(&self) -> f32 { self.pos[0] - self.half }
    #[inline]
    pub fn max_x(&self) -> f32 { self.pos[0] + self.half }
    #[inline]
    pub fn min_y(&self) -> f32 { self.pos[1] - self.half }
    #[inline]
    pub fn max_y(&self) -> f32 { self.pos[1] + self.half }
    #[inline]
    pub fn min_z(&self) -> f32 { self.pos[2] - self.half }
    #[inline]
    pub fn max_z(&self) -> f32 { self.pos[2] + self.half }
}

#[derive(Clone, Copy)]
pub struct PlayerInput {
    pub move_x: f32,
    pub move_y: f32,
    pub jump_pressed: bool,
    pub jump_held: bool,
    pub dash_pressed: bool,
    pub cam_orbit: f32,
    pub cam_pitch_in: f32,
    pub cam_zoom: f32,
    pub cam_reset: bool,
}

pub struct StepFeedback {
    pub jumped: bool,
    pub double_jumped: bool,
    pub landed_speed: f32,
    pub bounced: bool,
    pub dashed: bool,
    pub dash_trail: bool,
    pub crumbled_pos: Option<[f32; 3]>,
    pub collected_pos: Option<[f32; 3]>,
    pub collected_combo: u8,
    pub checkpoint_reached: bool,
    pub fell: bool,
    pub won_now: bool,
}

impl StepFeedback {
    pub const NONE: Self = Self {
        jumped: false,
        double_jumped: false,
        landed_speed: 0.0,
        bounced: false,
        dashed: false,
        dash_trail: false,
        crumbled_pos: None,
        collected_pos: None,
        collected_combo: 0,
        checkpoint_reached: false,
        fell: false,
        won_now: false,
    };
}

pub struct Player {
    pub id: EntityId,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub yaw: f32,
    pub flip_x: f32,
    pub squash_y: f32,
    pub squash_xz: f32,
    pub grounded: Option<usize>,
    pub coyote_timer: f32,
    pub jump_buffer: f32,
    pub air_jumps: u8,
    pub dash_timer: f32,
    pub dash_cooldown: f32,
    pub dash_dir: [f32; 2],
    pub checkpoint_pos: [f32; 3],
    pub checkpoint_idx: usize,
    pub active_checkpoint_plat: Option<[f32; 3]>,
}

pub struct ShadowHit {
    pub ground_y: f32,
    pub height: f32,
    pub clamped_x: f32,
    pub clamped_z: f32,
    pub radius: f32,
}

pub fn step_platforms(
    platforms: &mut [Platform; MAX_PLATFORMS],
    count: usize,
    player_grounded: &mut Option<usize>,
    dt: f32,
    t: f32,
    fb: &mut StepFeedback,
) {
    let mut idx = 0;
    while idx < count {
        let plat = &mut platforms[idx];
        if plat.kind == PlatformKind::Moving {
            let offset = sin(t * plat.move_speed + plat.move_phase) * plat.move_amp;
            let nx = plat.base_pos[0] + plat.move_axis[0] * offset;
            let ny = plat.base_pos[1] + plat.move_axis[1] * offset;
            let nz = plat.base_pos[2] + plat.move_axis[2] * offset;
            plat.delta = [nx - plat.pos[0], ny - plat.pos[1], nz - plat.pos[2]];
            plat.pos = [nx, ny, nz];
            set_pos(plat.id, plat.pos);
        } else {
            plat.delta = [0.0; 3];
        }

        if plat.kind == PlatformKind::Crumble {
            if plat.crumble_state == 1 {
                plat.crumble_timer -= dt;
                let shake = sin(t * 52.0) * 0.075;
                set_pos(
                    plat.id,
                    [plat.base_pos[0] + shake, plat.base_pos[1], plat.base_pos[2] - shake],
                );
                if plat.crumble_timer <= 0.0 {
                    plat.crumble_state = 2;
                    plat.crumble_timer = CRUMBLE_RESPAWN_SECS;
                    set_visible(plat.id, false);
                    if *player_grounded == Some(idx) {
                        *player_grounded = None;
                    }
                    fb.crumbled_pos = Some(plat.base_pos);
                }
            } else if plat.crumble_state == 2 {
                plat.crumble_timer -= dt;
                if plat.crumble_timer <= 0.0 {
                    plat.crumble_state = 0;
                    plat.pos = plat.base_pos;
                    set_pos(plat.id, plat.base_pos);
                    set_visible(plat.id, true);
                }
            }
        }
        idx += 1;
    }
}

pub fn step_player_motion(
    player: &mut Player,
    platforms: &mut [Platform],
    cam_yaw: f32,
    dt: f32,
    input: PlayerInput,
    jumps_total: &mut u32,
    fb: &mut StepFeedback,
) {
    if let Some(g_idx) = player.grounded {
        let d = platforms[g_idx].delta;
        player.pos[0] += d[0];
        player.pos[1] += d[1];
        player.pos[2] += d[2];
    }

    let fwd_x = -sin(cam_yaw);
    let fwd_z = -cos(cam_yaw);
    let right_x = cos(cam_yaw);
    let right_z = -sin(cam_yaw);

    let mut wish_x = right_x * input.move_x + fwd_x * input.move_y;
    let mut wish_z = right_z * input.move_x + fwd_z * input.move_y;
    let wish_len = sqrt(wish_x * wish_x + wish_z * wish_z);
    if wish_len > 1.0 {
        wish_x /= wish_len;
        wish_z /= wish_len;
    }

    if player.grounded.is_some() {
        player.coyote_timer = COYOTE_TIME;
        player.air_jumps = 1;
    } else {
        player.coyote_timer = (player.coyote_timer - dt).max(0.0);
    }
    if input.jump_pressed {
        player.jump_buffer = JUMP_BUFFER_TIME;
    } else {
        player.jump_buffer = (player.jump_buffer - dt).max(0.0);
    }
    if player.dash_cooldown > 0.0 {
        player.dash_cooldown = (player.dash_cooldown - dt).max(0.0);
    }

    if input.dash_pressed && player.dash_cooldown <= 0.0 && player.dash_timer <= 0.0 {
        let (dx, dz) = if wish_len > 0.12 {
            let n = wish_len.max(1e-4);
            (wish_x / n, wish_z / n)
        } else {
            (sin(player.yaw), cos(player.yaw))
        };
        player.dash_dir = [dx, dz];
        player.dash_timer = DASH_DURATION;
        player.dash_cooldown = DASH_COOLDOWN;
        player.vel[0] = dx * DASH_SPEED;
        player.vel[2] = dz * DASH_SPEED;
        player.vel[1] = player.vel[1].max(1.3);
        player.squash_y = 0.78;
        player.squash_xz = 1.24;
        fb.dashed = true;
    }

    if player.dash_timer > 0.0 {
        player.dash_timer = (player.dash_timer - dt).max(0.0);
        player.vel[0] = player.dash_dir[0] * DASH_SPEED;
        player.vel[2] = player.dash_dir[1] * DASH_SPEED;
        fb.dash_trail = true;
        if player.dash_timer == 0.0 {
            player.vel[0] = player.dash_dir[0] * (MAX_MOVE_SPEED * 0.75);
            player.vel[2] = player.dash_dir[1] * (MAX_MOVE_SPEED * 0.75);
        }
    } else {
        let on_ground = player.grounded.is_some();
        let base_accel = if on_ground { GROUND_ACCEL } else { AIR_ACCEL };
        let drag = if on_ground { GROUND_FRICTION } else { AIR_DRAG };

        if wish_len > 0.06 {
            let target_vx = wish_x * MAX_MOVE_SPEED;
            let target_vz = wish_z * MAX_MOVE_SPEED;
            let dot = player.vel[0] * wish_x + player.vel[2] * wish_z;
            let accel = if on_ground && dot < 0.0 {
                base_accel * TURN_BOOST
            } else {
                base_accel
            };
            let dvx = target_vx - player.vel[0];
            let dvz = target_vz - player.vel[2];
            let dlen = sqrt(dvx * dvx + dvz * dvz);
            let step_v = accel * dt;
            if dlen <= step_v || dlen < 1e-4 {
                player.vel[0] = target_vx;
                player.vel[2] = target_vz;
            } else {
                player.vel[0] += (dvx / dlen) * step_v;
                player.vel[2] += (dvz / dlen) * step_v;
            }
            let target_yaw = atan2(wish_x, wish_z);
            player.yaw = lerp_angle(player.yaw, target_yaw, (dt * 15.0).min(1.0));
        } else {
            let spd = sqrt(player.vel[0] * player.vel[0] + player.vel[2] * player.vel[2]);
            let decel = drag * dt;
            if spd <= decel || spd < 1e-4 {
                player.vel[0] = 0.0;
                player.vel[2] = 0.0;
            } else {
                let keep = (spd - decel) / spd;
                player.vel[0] *= keep;
                player.vel[2] *= keep;
            }
        }
    }

    if player.jump_buffer > 0.0 {
        if player.coyote_timer > 0.0 {
            player.vel[1] = JUMP_VEL;
            player.grounded = None;
            player.coyote_timer = 0.0;
            player.jump_buffer = 0.0;
            player.dash_timer = 0.0;
            player.squash_y = 1.28;
            player.squash_xz = 0.84;
            *jumps_total = jumps_total.saturating_add(1);
            fb.jumped = true;
        } else if player.air_jumps > 0 {
            player.vel[1] = DOUBLE_JUMP_VEL;
            player.air_jumps -= 1;
            player.jump_buffer = 0.0;
            player.dash_timer = 0.0;
            player.flip_x = core::f32::consts::TAU;
            player.squash_y = 1.32;
            player.squash_xz = 0.82;
            *jumps_total = jumps_total.saturating_add(1);
            fb.double_jumped = true;
        }
    }

    if !input.jump_held && player.vel[1] > 4.4 {
        player.vel[1] *= 1.0 - (dt * 9.0).min(0.5);
    }

    if player.dash_timer <= 0.0 {
        player.vel[1] = (player.vel[1] - GRAVITY * dt).max(-MAX_FALL_SPEED);
    }

    resolve_axis_horiz(player, platforms, 0, dt);
    resolve_axis_horiz(player, platforms, 2, dt);
    resolve_axis_y(player, platforms, dt, fb);
}

fn resolve_axis_horiz(
    player: &mut Player,
    platforms: &[Platform],
    axis: usize,
    dt: f32,
) {
    player.pos[axis] += player.vel[axis] * dt;
    let p = player.pos;
    let h = PLAYER_HALF;
    let other = if axis == 0 { 2 } else { 0 };
    let mut idx = 0;
    while idx < platforms.len() {
        let plat = platforms[idx];
        let (o_min, o_max) = if other == 0 {
            (plat.min_x(), plat.max_x())
        } else {
            (plat.min_z(), plat.max_z())
        };
        if !plat.is_collidable()
            || p[1] + h <= plat.min_y() + 0.04
            || p[1] - h >= plat.max_y() - 0.04
            || p[other] + h <= o_min + 0.02
            || p[other] - h >= o_max - 0.02
        {
            idx += 1;
            continue;
        }
        let (a_min, a_max) = if axis == 0 {
            (plat.min_x(), plat.max_x())
        } else {
            (plat.min_z(), plat.max_z())
        };
        if p[axis] + h > a_min && p[axis] - h < a_max {
            // Ledge forgiveness: se o fundo do cubo esta quase acima do topo, sobe suavemente a quina.
            let step_up = plat.max_y() - (p[1] - h);
            if step_up > 0.0 && step_up <= LEDGE_STEP_TOLERANCE && player.vel[1] >= -2.5 {
                player.pos[1] = plat.max_y() + h + 0.002;
                idx += 1;
                continue;
            }
            if player.vel[axis] > 0.0 {
                player.pos[axis] = a_min - h;
            } else if player.vel[axis] < 0.0 {
                player.pos[axis] = a_max + h;
            }
            player.vel[axis] = 0.0;
            break;
        }
        idx += 1;
    }
}

fn resolve_axis_y(
    player: &mut Player,
    platforms: &mut [Platform],
    dt: f32,
    fb: &mut StepFeedback,
) {
    let was_grounded = player.grounded.is_some();
    let prev_top = player.pos[1] + PLAYER_HALF;
    player.pos[1] += player.vel[1] * dt;
    player.grounded = None;

    let p = player.pos;
    let h = PLAYER_HALF;
    let mut idx = 0;
    while idx < platforms.len() {
        let plat = platforms[idx];
        if !plat.is_collidable()
            || p[0] + h <= plat.min_x() + 0.02
            || p[0] - h >= plat.max_x() - 0.02
            || p[2] + h <= plat.min_z() + 0.02
            || p[2] - h >= plat.max_z() - 0.02
        {
            idx += 1;
            continue;
        }
        if p[1] + h > plat.min_y() && p[1] - h < plat.max_y() {
            if player.vel[1] <= 0.0 {
                let impact = -player.vel[1];
                player.pos[1] = plat.max_y() + h;
                if plat.kind == PlatformKind::Bounce {
                    player.vel[1] = BOUNCE_VEL;
                    player.grounded = None;
                    player.air_jumps = 1;
                    player.dash_cooldown = 0.0;
                    player.squash_y = 1.42;
                    player.squash_xz = 0.76;
                    fb.bounced = true;
                } else {
                    player.vel[1] = 0.0;
                    player.grounded = Some(idx);
                    if !was_grounded && impact > 2.2 {
                        fb.landed_speed = impact;
                        let sq = (impact * 0.018).clamp(0.06, 0.28);
                        player.squash_y = 1.0 - sq;
                        player.squash_xz = 1.0 + sq * 0.65;
                    }
                    if plat.kind == PlatformKind::Crumble && platforms[idx].crumble_state == 0 {
                        platforms[idx].crumble_state = 1;
                        platforms[idx].crumble_timer = CRUMBLE_HOLD_SECS;
                    }
                    if plat.kind == PlatformKind::Checkpoint && !platforms[idx].lit_checkpoint {
                        platforms[idx].lit_checkpoint = true;
                        if idx >= player.checkpoint_idx {
                            player.checkpoint_idx = idx;
                            player.checkpoint_pos = [plat.pos[0], plat.max_y() + h + 0.2, plat.pos[2]];
                            player.active_checkpoint_plat = Some([plat.pos[0], plat.max_y(), plat.pos[2]]);
                            fb.checkpoint_reached = true;
                        }
                    }
                }
                break;
            } else if prev_top <= plat.min_y() + 0.25 {
                player.pos[1] = plat.min_y() - h;
                player.vel[1] = 0.0;
                break;
            }
        }
        idx += 1;
    }
}

/// Encontra a plataforma diretamente abaixo do cubo para posicionar a sombra 3D Z-tested sem vazar das bordas.
pub fn find_ground_shadow(
    player_pos: [f32; 3],
    platforms: &[Platform; MAX_PLATFORMS],
    count: usize,
) -> Option<ShadowHit> {
    let px = player_pos[0];
    let py = player_pos[1] - PLAYER_HALF;
    let pz = player_pos[2];
    let mut best: Option<ShadowHit> = None;

    let mut i = 0;
    while i < count {
        let plat = platforms[i];
        if plat.is_collidable()
            && px >= plat.min_x() - 0.10
            && px <= plat.max_x() + 0.10
            && pz >= plat.min_z() - 0.10
            && pz <= plat.max_z() + 0.10
            && plat.max_y() <= py + 0.12
        {
            let is_higher = best.as_ref().is_none_or(|b| plat.max_y() > b.ground_y);
            if is_higher {
                let height = (py - plat.max_y()).max(0.0);
                let ideal_r = (0.52 * (1.0 - height * 0.045)).clamp(0.24, 0.56);
                let max_r = (plat.half - 0.06).max(0.20);
                let radius = ideal_r.min(max_r);
                let cx = px.clamp(plat.min_x() + radius, plat.max_x() - radius);
                let cz = pz.clamp(plat.min_z() + radius, plat.max_z() - radius);
                best = Some(ShadowHit {
                    ground_y: plat.max_y(),
                    height,
                    clamped_x: cx,
                    clamped_z: cz,
                    radius,
                });
            }
        }
        i += 1;
    }
    best
}
