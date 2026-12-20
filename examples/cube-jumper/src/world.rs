//! Orquestracao do mundo 3D: pool de entidades texturizadas, camera com look-ahead, combo e progressao.

use ps2::prelude::*;

use crate::assets::GameAssets;
use crate::levels::{PlatformKind, LEVELS, LEVEL_COUNT, MAX_CRYSTALS, MAX_PLATFORMS};
use crate::lighting::{bright_tint, tex_tint, DynamicLighting};
use crate::models::{CheckpointAnchor, MAX_CHECKPOINT_TOTEMS};
use crate::physics::{
    find_ground_shadow, step_platforms, step_player_motion, Platform, Player, PlayerInput,
    StepFeedback, DASH_COOLDOWN, MAX_MOVE_SPEED, PLAYER_HALF,
};
use crate::visuals::{spawn_faceted_gem, VisualRig};

const BASE_FOV_DEG: f32 = 60.0;
const COMBO_WINDOW_SECS: f32 = 5.5;

#[derive(Clone, Copy)]
pub struct Crystal {
    pub id: EntityId,
    pub active: bool,
    pub pos: [f32; 3],
    pub collected: bool,
    pub phase: f32,
}

pub struct World {
    pub level_idx: usize,
    pub assets: GameAssets,
    pub player: Player,
    pub platforms: [Platform; MAX_PLATFORMS],
    pub platform_count: usize,
    pub crystals: [Crystal; MAX_CRYSTALS],
    pub crystal_count: usize,
    pub goal_pos: [f32; 3],
    pub visuals: VisualRig,
    pub lighting: DynamicLighting,

    pub cam_yaw: f32,
    pub cam_pitch: f32,
    pub cam_dist: f32,
    pub cam_sens_idx: usize,
    pub invert_cam_x: bool,
    pub fov_deg: f32,
    pub eye: [f32; 3],
    pub target: [f32; 3],

    pub crystals_got: u32,
    pub combo_count: u8,
    pub combo_timer: f32,
    pub jumps_total: u32,
    pub falls_total: u32,
    pub elapsed: f32,
    pub won: bool,
    pub new_record: bool,
    pub earned_medal: u8,
    pub paused: bool,
    pub msg: StackStr<60>,
    pub msg_timer: f32,
}

impl World {
    pub fn init(fog_enabled: bool, cam_sens_idx: usize, invert_cam_x: bool) -> Self {
        let assets = GameAssets::load();
        let player_id = Entity::cube([0.0, 0.56, 0.0], PLAYER_HALF)
            .material(assets.player_material())
            .tint(tex_tint(WHITE))
            .spawn();

        let mut platforms = [Platform::empty(player_id); MAX_PLATFORMS];
        let mut i = 0;
        while i < MAX_PLATFORMS {
            let id = Entity::cube([0.0, -50.0, 0.0], 1.0)
                .tint(tex_tint(WHITE))
                .visible(false)
                .spawn();
            platforms[i] = Platform::empty(id);
            i += 1;
        }

        let mut crystals = [Crystal {
            id: player_id,
            active: false,
            pos: [0.0; 3],
            collected: false,
            phase: 0.0,
        }; MAX_CRYSTALS];
        let mut c = 0;
        while c < MAX_CRYSTALS {
            let id = spawn_faceted_gem(
                [0.0, -50.0, 0.0],
                0.24,
                assets.crystal_material(),
                bright_tint(rgb(130, 245, 255)),
            );
            id.set_visible(false);
            crystals[c] = Crystal {
                id,
                active: false,
                pos: [0.0; 3],
                collected: false,
                phase: (c as f32) * 0.85,
            };
            c += 1;
        }

        let visuals = VisualRig::init(&assets);
        let lighting = DynamicLighting::new(LEVELS[0].lighting, fog_enabled);

        let mut w = Self {
            level_idx: 0,
            assets,
            player: Player {
                id: player_id,
                pos: [0.0, 0.56, 1.2],
                vel: [0.0; 3],
                yaw: core::f32::consts::PI,
                flip_x: 0.0,
                squash_y: 1.0,
                squash_xz: 1.0,
                grounded: None,
                coyote_timer: 0.0,
                jump_buffer: 0.0,
                air_jumps: 1,
                dash_timer: 0.0,
                dash_cooldown: 0.0,
                dash_dir: [0.0, -1.0],
                checkpoint_pos: [0.0, 0.56, 1.2],
                checkpoint_idx: 0,
                active_checkpoint_plat: None,
            },
            platforms,
            platform_count: 0,
            crystals,
            crystal_count: 0,
            goal_pos: [0.0, 10.0, 0.0],
            visuals,
            lighting,
            cam_yaw: 0.0,
            cam_pitch: 0.36,
            cam_dist: 6.4,
            cam_sens_idx: cam_sens_idx.min(2),
            invert_cam_x,
            fov_deg: BASE_FOV_DEG,
            eye: [0.0, 3.0, 7.6],
            target: [0.0, 0.56, 1.2],
            crystals_got: 0,
            combo_count: 0,
            combo_timer: 0.0,
            jumps_total: 0,
            falls_total: 0,
            elapsed: 0.0,
            won: false,
            new_record: false,
            earned_medal: 0,
            paused: false,
            msg: StackStr::new(),
            msg_timer: 0.0,
        };
        w.load_level(0);
        w
    }

    pub fn cam_sens_scale(&self) -> f32 {
        match self.cam_sens_idx {
            0 => 0.65,
            2 => 1.45,
            _ => 1.0,
        }
    }

    pub fn cam_sens_label(&self) -> &'static str {
        match self.cam_sens_idx {
            0 => "BAIXA",
            2 => "ALTA",
            _ => "MEDIA",
        }
    }

    pub fn load_level(&mut self, idx: usize) {
        let lvl_idx = idx % LEVEL_COUNT;
        let def = &LEVELS[lvl_idx];
        self.level_idx = lvl_idx;

        self.player.pos = def.spawn;
        self.player.vel = [0.0; 3];
        self.player.yaw = def.spawn_yaw;
        self.player.flip_x = 0.0;
        self.player.squash_y = 1.0;
        self.player.squash_xz = 1.0;
        self.player.grounded = None;
        self.player.coyote_timer = 0.0;
        self.player.jump_buffer = 0.0;
        self.player.air_jumps = 1;
        self.player.dash_timer = 0.0;
        self.player.dash_cooldown = 0.0;
        self.player.checkpoint_pos = def.spawn;
        self.player.checkpoint_idx = 0;
        self.player.active_checkpoint_plat = None;

        self.platform_count = def.platforms.len().min(MAX_PLATFORMS);
        let mut i = 0;
        while i < MAX_PLATFORMS {
            if i < self.platform_count {
                let spec = def.platforms[i];
                let pos = [spec.cx, spec.top_y - spec.half, spec.cz];
                let p = &mut self.platforms[i];
                p.active = true;
                p.base_pos = pos;
                p.pos = pos;
                p.delta = [0.0; 3];
                p.half = spec.half;
                p.kind = spec.kind;
                p.is_goal_pad = spec.is_goal_pad;
                p.move_axis = spec.move_axis;
                p.move_amp = spec.move_amp;
                p.move_speed = spec.move_speed;
                p.move_phase = spec.move_phase;
                p.color = spec.color;
                p.lit_checkpoint = false;
                p.crumble_state = 0;
                p.crumble_timer = 0.0;

                let mat = self.assets.platform_material(spec.kind, spec.is_goal_pad);
                p.id.update(|e| {
                    e.visible(true)
                        .material(mat)
                        .pos(pos)
                        .rot([0.0; 3])
                        .scale(spec.half)
                        .tint(tex_tint(spec.color));
                });
            } else {
                self.platforms[i].active = false;
                self.platforms[i].id.set_visible(false);
            }
            i += 1;
        }

        self.crystal_count = def.crystals.len().min(MAX_CRYSTALS);
        let mut c = 0;
        while c < MAX_CRYSTALS {
            if c < self.crystal_count {
                let pos = def.crystals[c];
                let cr = &mut self.crystals[c];
                cr.active = true;
                cr.pos = pos;
                cr.collected = false;
                cr.id.update(|e| {
                    e.visible(true)
                        .pos(pos)
                        .tint(bright_tint(rgb(138, 246, 255)));
                });
            } else {
                self.crystals[c].active = false;
                self.crystals[c].id.set_visible(false);
            }
            c += 1;
        }

        // Coleta ancoras dos Totens de Checkpoint (1 por hub, na borda segura).
        let mut cp_anchors = [CheckpointAnchor { pos: [0.0; 3] }; MAX_CHECKPOINT_TOTEMS];
        let mut cp_count = 0usize;
        let mut idx_p = 0usize;
        while idx_p < self.platform_count {
            let spec = def.platforms[idx_p];
            if spec.kind == PlatformKind::Checkpoint && cp_count < MAX_CHECKPOINT_TOTEMS {
                let mut duplicate = false;
                let mut k = 0usize;
                while k < cp_count {
                    let dx = cp_anchors[k].pos[0] - spec.cx;
                    let dz = cp_anchors[k].pos[2] - spec.cz;
                    if dx * dx + dz * dz < 14.0 {
                        duplicate = true;
                        break;
                    }
                    k += 1;
                }
                if !duplicate {
                    let off = spec.half * 0.52;
                    cp_anchors[cp_count] = CheckpointAnchor {
                        pos: [spec.cx - off, spec.top_y, spec.cz - off],
                    };
                    cp_count += 1;
                }
            }
            idx_p += 1;
        }

        self.goal_pos = def.goal;
        self.visuals.load_level(def, &cp_anchors[..cp_count]);
        self.lighting.apply_level(def.lighting);

        self.cam_yaw = 0.0;
        self.cam_pitch = 0.36;
        self.cam_dist = 6.4;
        self.fov_deg = BASE_FOV_DEG;
        Render3d::set_view(self.fov_deg, 0.1, 160.0);

        self.crystals_got = 0;
        self.combo_count = 0;
        self.combo_timer = 0.0;
        self.jumps_total = 0;
        self.falls_total = 0;
        self.elapsed = 0.0;
        self.won = false;
        self.new_record = false;
        self.earned_medal = 0;
        self.paused = false;

        self.post_msg(def.subtitle, 4.0);
        self.apply_camera(1.0);
    }

    /// Cena 3D cinematografica girando suavemente ao fundo da Tela de Titulo.
    pub fn step_title(&mut self, dt: f32, t: f32) {
        let mut dummy_fb = StepFeedback::NONE;
        let mut no_ground = None;
        step_platforms(&mut self.platforms, self.platform_count, &mut no_ground, dt, t, &mut dummy_fb);

        let spawn = LEVELS[self.level_idx].spawn;
        let hover_y = spawn[1] + 0.72 + 0.28 * sin(t * 2.4);
        self.player.pos = [spawn[0], hover_y, spawn[2]];
        self.player.vel = [0.0; 3];
        self.player.grounded = None;
        self.player.air_jumps = 1;
        let pulse = 1.06 + 0.04 * sin(t * 4.4);
        self.player.squash_y = pulse;
        self.player.squash_xz = pulse;

        self.cam_yaw += dt * 0.24;
        self.cam_pitch = 0.34 + 0.06 * sin(t * 0.52);
        self.cam_dist = 7.4 + 0.55 * sin(t * 0.36);

        let cp = cos(self.cam_pitch);
        let sp = sin(self.cam_pitch);
        let sy = sin(self.cam_yaw);
        let cy = cos(self.cam_yaw);

        self.target = [spawn[0], spawn[1] + 0.65, spawn[2] - 0.8];
        self.eye = [
            self.target[0] + self.cam_dist * cp * sy,
            self.target[1] + self.cam_dist * sp,
            self.target[2] + self.cam_dist * cp * cy,
        ];
        set_camera(self.eye, self.target);

        self.update_visuals_and_lights(dt, t);
        set_rot(
            self.player.id,
            [0.36 * sin(t * 1.3), t * 1.15, 0.28 * cos(t * 1.05)],
        );
    }

    pub fn post_msg(&mut self, text: &str, secs: f32) {
        self.msg.set(text);
        self.msg_timer = secs;
    }

    pub fn step(&mut self, dt: f32, t: f32, input: PlayerInput) -> StepFeedback {
        let mut fb = StepFeedback::NONE;

        if self.msg_timer > 0.0 {
            self.msg_timer = (self.msg_timer - dt).max(0.0);
        }
        if self.combo_timer > 0.0 {
            self.combo_timer = (self.combo_timer - dt).max(0.0);
            if self.combo_timer == 0.0 {
                self.combo_count = 0;
            }
        }
        if self.paused {
            self.update_visuals_and_lights(dt, t);
            return fb;
        }
        if !self.won {
            self.elapsed += dt;
        }

        step_platforms(
            &mut self.platforms,
            self.platform_count,
            &mut self.player.grounded,
            dt,
            t,
            &mut fb,
        );

        let sens = self.cam_sens_scale();
        let orbit_sign = if self.invert_cam_x { -1.0 } else { 1.0 };
        if input.cam_reset {
            self.cam_yaw = self.player.yaw - core::f32::consts::PI;
            self.cam_pitch = 0.36;
            self.cam_dist = 6.4;
        } else {
            self.cam_yaw += input.cam_orbit * orbit_sign * 2.15 * sens * dt;
            self.cam_pitch = (self.cam_pitch - input.cam_pitch_in * 1.45 * sens * dt).clamp(0.14, 1.05);
            self.cam_dist = (self.cam_dist + input.cam_zoom * 3.5 * dt).clamp(4.0, 9.6);
        }

        let target_fov = if self.player.dash_timer > 0.0 || self.player.vel[1] > 12.0 {
            68.0
        } else {
            BASE_FOV_DEG
        };
        let next_fov = self.fov_deg + (target_fov - self.fov_deg) * (dt * 10.0).min(1.0);
        if (next_fov - self.fov_deg).abs() > 0.02 {
            self.fov_deg = next_fov;
            Render3d::set_view(self.fov_deg, 0.1, 160.0);
        }

        step_player_motion(
            &mut self.player,
            &mut self.platforms[..self.platform_count],
            self.cam_yaw,
            dt,
            input,
            &mut self.jumps_total,
            &mut fb,
        );

        if fb.bounced {
            self.post_msg("IMPULSO DE TRAMPOLIM!", 1.5);
        } else if fb.checkpoint_reached {
            self.post_msg("CHECKPOINT ATIVADO!", 2.4);
        }

        // Coleta de cristais com sistema de combo.
        let mut c_idx = 0;
        while c_idx < self.crystal_count {
            let c = &mut self.crystals[c_idx];
            if c.active && !c.collected {
                let dx = self.player.pos[0] - c.pos[0];
                let dy = self.player.pos[1] - c.pos[1];
                let dz = self.player.pos[2] - c.pos[2];
                if dx * dx + dy * dy + dz * dz < 0.92 * 0.92 {
                    c.collected = true;
                    set_visible(c.id, false);
                    self.crystals_got += 1;
                    self.combo_count = self.combo_count.saturating_add(1).min(8);
                    self.combo_timer = COMBO_WINDOW_SECS;
                    fb.collected_pos = Some(c.pos);
                    fb.collected_combo = self.combo_count;
                }
            }
            c_idx += 1;
        }
        if fb.collected_pos.is_some() {
            if self.crystals_got as usize == self.crystal_count {
                self.post_msg("TODOS OS CRISTAIS COLETADOS! 100%!", 2.8);
            } else if fb.collected_combo >= 2 {
                self.post_msg("COMBO DE CRISTAIS!", 1.9);
            } else {
                self.post_msg("Cristal de energia coletado!", 1.7);
            }
        }

        // Alcance da meta.
        if !self.won {
            let dx = self.player.pos[0] - self.goal_pos[0];
            let dy = self.player.pos[1] - self.goal_pos[1];
            let dz = self.player.pos[2] - self.goal_pos[2];
            if dx * dx + dy * dy + dz * dz < 1.24 * 1.24 {
                self.won = true;
                fb.won_now = true;
                self.post_msg("ALTAR ALCANCADO! [X] Proxima Fase  [SEL] Repetir", 8.0);
            }
        }

        // Queda no abismo -> respawn no checkpoint.
        if self.player.pos[1] < LEVELS[self.level_idx].fall_y {
            self.player.pos = self.player.checkpoint_pos;
            self.player.vel = [0.0; 3];
            self.player.grounded = None;
            self.player.air_jumps = 1;
            self.player.dash_timer = 0.0;
            self.combo_count = 0;
            self.combo_timer = 0.0;
            self.falls_total = self.falls_total.saturating_add(1);
            let mut k = 0;
            while k < self.platform_count {
                let plat = &mut self.platforms[k];
                if plat.kind == PlatformKind::Crumble && plat.crumble_state != 0 {
                    plat.crumble_state = 0;
                    plat.crumble_timer = 0.0;
                    plat.pos = plat.base_pos;
                    set_pos(plat.id, plat.base_pos);
                    set_visible(plat.id, true);
                }
                k += 1;
            }
            fb.fell = true;
            self.post_msg("Retornando ao ultimo checkpoint...", 2.0);
        }

        self.apply_camera((dt * 8.5).min(1.0));
        self.update_visuals_and_lights(dt, t);
        fb
    }

    fn apply_camera(&mut self, smooth: f32) {
        // Leve look-ahead na direcao da velocidade horizontal para melhorar leitura de saltos.
        let lead_x = (self.player.vel[0] * 0.08).clamp(-0.65, 0.65);
        let lead_z = (self.player.vel[2] * 0.08).clamp(-0.65, 0.65);
        let want_target = [
            self.player.pos[0] + lead_x,
            self.player.pos[1] + 0.48,
            self.player.pos[2] + lead_z,
        ];
        self.target[0] += (want_target[0] - self.target[0]) * smooth;
        self.target[1] += (want_target[1] - self.target[1]) * smooth;
        self.target[2] += (want_target[2] - self.target[2]) * smooth;

        let cp = cos(self.cam_pitch);
        let sp = sin(self.cam_pitch);
        let sy = sin(self.cam_yaw);
        let cy = cos(self.cam_yaw);

        self.eye = [
            self.target[0] + self.cam_dist * cp * sy,
            self.target[1] + self.cam_dist * sp,
            self.target[2] + self.cam_dist * cp * cy,
        ];
        set_camera(self.eye, self.target);
    }

    fn update_visuals_and_lights(&mut self, dt: f32, t: f32) {
        let rec = (dt * 12.0).min(1.0);
        self.player.squash_y += (1.0 - self.player.squash_y) * rec;
        self.player.squash_xz += (1.0 - self.player.squash_xz) * rec;
        if self.player.flip_x > 0.0 {
            self.player.flip_x = (self.player.flip_x - dt * 15.0).max(0.0);
        }

        let tilt = (self.speed_horiz() / MAX_MOVE_SPEED).min(1.2) * 0.16;
        let p_col = if self.player.dash_timer > 0.0 {
            bright_tint(rgb(255, 224, 118))
        } else if self.player.air_jumps == 0 && self.player.grounded.is_none() {
            tex_tint(rgb(186, 218, 255))
        } else {
            tex_tint(rgb(245, 252, 255))
        };
        self.player.id.update(|e| {
            e.pos(self.player.pos)
                .rot([tilt + self.player.flip_x, self.player.yaw, 0.0])
                .scale_xyz([
                    PLAYER_HALF * self.player.squash_xz,
                    PLAYER_HALF * self.player.squash_y,
                    PLAYER_HALF * self.player.squash_xz,
                ])
                .tint(p_col);
        });

        let mut nearest_beacon: Option<([f32; 3], bool, f32)> = None;
        let mut p_idx = 0;
        while p_idx < self.platform_count {
            let plat = self.platforms[p_idx];
            if plat.is_collidable() {
                if plat.kind == PlatformKind::Bounce || plat.lit_checkpoint {
                    let dx = plat.pos[0] - self.player.pos[0];
                    let dy = plat.pos[1] - self.player.pos[1];
                    let dz = plat.pos[2] - self.player.pos[2];
                    let d2 = dx * dx + dy * dy + dz * dz;
                    if nearest_beacon.is_none_or(|(_, _, best)| d2 < best) {
                        nearest_beacon = Some((
                            [plat.pos[0], plat.max_y(), plat.pos[2]],
                            plat.kind == PlatformKind::Bounce,
                            d2,
                        ));
                    }
                }

                // Tinta direta calibrada para GS Modulate (sem duplo escurecimento!).
                let tint = if plat.kind == PlatformKind::Bounce {
                    let pulse = 0.5 + 0.5 * sin(t * 6.0);
                    tex_tint(lerp_color(plat.color, rgb(255, 255, 255), pulse * 0.25))
                } else if plat.lit_checkpoint {
                    let pulse = 0.5 + 0.5 * sin(t * 3.8);
                    bright_tint(lerp_color(rgb(120, 236, 255), rgb(255, 228, 128), 0.35 + 0.35 * pulse))
                } else if plat.kind == PlatformKind::Crumble && plat.crumble_state == 1 {
                    let flash = 0.5 + 0.5 * sin(t * 26.0);
                    bright_tint(lerp_color(rgb(255, 118, 86), rgb(255, 245, 214), flash * 0.65))
                } else {
                    tex_tint(plat.color)
                };
                set_tint(plat.id, tint);
            }
            p_idx += 1;
        }

        let mut c = 0;
        while c < self.crystal_count {
            let cr = self.crystals[c];
            if cr.active && !cr.collected {
                let bob = 0.16 * sin(t * 2.9 + cr.phase);
                let cpos = [cr.pos[0], cr.pos[1] + bob, cr.pos[2]];
                let shimmer = 0.5 + 0.5 * sin(t * 5.0 + cr.phase);
                let ctint =
                    bright_tint(lerp_color(rgb(112, 238, 255), rgb(225, 252, 255), shimmer * 0.45));
                cr.id.update(|e| {
                    e.pos(cpos)
                        .rot([0.35 * sin(t * 1.8 + cr.phase), t * 2.4 + cr.phase, 0.25])
                        .tint(ctint);
                });
            }
            c += 1;
        }

        let shadow = find_ground_shadow(self.player.pos, &self.platforms, self.platform_count);
        self.visuals.update(
            t,
            self.goal_pos,
            self.player.active_checkpoint_plat,
            shadow.as_ref(),
        );

        self.lighting.update_frame_lights(
            t,
            self.player.pos,
            self.player.dash_timer > 0.0,
            self.goal_pos,
            nearest_beacon.map(|(p, b, _)| (p, b)),
        );
    }

    pub fn speed_horiz(&self) -> f32 {
        sqrt(self.player.vel[0] * self.player.vel[0] + self.player.vel[2] * self.player.vel[2])
    }

    pub fn dash_ready_ratio(&self) -> f32 {
        (1.0 - self.player.dash_cooldown / DASH_COOLDOWN).clamp(0.0, 1.0)
    }
}
