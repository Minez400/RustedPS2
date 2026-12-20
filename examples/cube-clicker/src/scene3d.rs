//! 3D PlayStation 2 startup crystal cube, orbiting orbs, rising monolith towers, and camera projection.

use ps2::prelude::*;

use crate::format::{scale_rgb, sqrt_f32, with_alpha};
use crate::game::{GameState, UPGRADES, UPGRADE_COUNT};

const CENTER: [f32; 3] = [0.0, 0.0, 0.0];
const PILLAR_SEGMENTS: usize = 4;
const PILLAR_RING_RADIUS: f32 = 7.4;
const TAN_HALF_FOV: f32 = 0.577_350_26; // tan(60 deg / 2), matching Camera::FRAC_PI_3

pub struct Scene3d {
    inner_heart: EntityId,
    cross_prism: EntityId,
    mid_crystal: EntityId,
    outer_glass: EntityId,
    orbs: [EntityId; UPGRADE_COUNT],
    pillars: [[EntityId; PILLAR_SEGMENTS]; UPGRADE_COUNT],
    golden_orb: EntityId,
    golden_pos: [f32; 3],

    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub auto_orbit: bool,
    eye: [f32; 3],
    target: [f32; 3],

    cube_spin: f32,
    orb_phase: f32,
    spin_boost: f32,
    click_recoil: f32,
    pub flash: f32,
}

impl Scene3d {
    pub fn init() -> Self {
        let theme = crate::game::THEMES[0];
        let inner_heart = spawn_colored_cube(CENTER, 0.38, with_alpha(theme.core, 0x80));
        let cross_prism = spawn_colored_cube(CENTER, 0.38, with_alpha(theme.core, 0x80));
        let mid_crystal = spawn_colored_cube(CENTER, 0.72, with_alpha(theme.outer, 0x52));
        let outer_glass = spawn_colored_cube(CENTER, 1.04, with_alpha(WHITE, 0x1E));

        let mut orbs = [inner_heart; UPGRADE_COUNT];
        for (i, meta) in UPGRADES.iter().enumerate() {
            orbs[i] = spawn_colored_cube([0.0, 0.0, 0.0], 0.14, with_alpha(meta.color, 0x80));
            set_visible(orbs[i], false);
        }

        let mut pillars = [[inner_heart; PILLAR_SEGMENTS]; UPGRADE_COUNT];
        let mut p_idx = 0;
        while p_idx < UPGRADE_COUNT {
            let mut seg = 0;
            while seg < PILLAR_SEGMENTS {
                // Opaque blocks avoid PS2 GS depth-sorting / Z-fighting glitches on stacked columns.
                pillars[p_idx][seg] = spawn_colored_cube(
                    [0.0, -4.0, -PILLAR_RING_RADIUS],
                    0.34,
                    rgba(14, 28, 68, 0x80),
                );
                seg += 1;
            }
            p_idx += 1;
        }

        let golden_orb = spawn_colored_cube([0.0, 0.0, 0.0], 0.24, rgba(255, 224, 68, 0x80));
        set_visible(golden_orb, false);

        set_ambient_light(0.24, 0.30, 0.48);
        set_directional_light(0, [-0.65, 0.85, 0.65], WHITE, 1.15);
        set_directional_light(1, [0.75, -0.45, -0.35], rgb(80, 140, 255), 0.72);

        let mut s = Self {
            inner_heart,
            cross_prism,
            mid_crystal,
            outer_glass,
            orbs,
            pillars,
            golden_orb,
            golden_pos: CENTER,
            yaw: 0.44,
            pitch: 0.24,
            distance: 5.4,
            auto_orbit: true,
            eye: [0.0, 1.3, 5.4],
            target: CENTER,
            cube_spin: 0.0,
            orb_phase: 0.0,
            spin_boost: 0.0,
            click_recoil: 0.0,
            flash: 0.0,
        };
        s.apply_camera();
        s
    }

    pub fn reset_camera(&mut self) {
        self.yaw = 0.44;
        self.pitch = 0.24;
        self.distance = 5.4;
        self.auto_orbit = true;
    }

    pub fn on_click(&mut self, is_crit: bool) {
        self.click_recoil = if is_crit { 1.0 } else { 0.68 };
        self.flash = if is_crit { 1.0 } else { 0.62 };
        self.spin_boost = (self.spin_boost + if is_crit { 2.8 } else { 1.4 }).min(6.5);
    }

    pub fn on_evolution(&mut self) {
        self.click_recoil = 1.15;
        self.flash = 1.25;
        self.spin_boost = 6.5;
    }

    pub fn update(&mut self, dt: f32, t: f32, game: &GameState, right_stick: [f32; 2], orbit_btn: f32, zoom_btn: f32) {
        if right_stick[0].abs() > 0.01 || right_stick[1].abs() > 0.01 || orbit_btn.abs() > 0.01 {
            self.auto_orbit = false;
            self.yaw += (right_stick[0] * 1.9 + orbit_btn * 1.45) * dt;
            self.pitch = (self.pitch - right_stick[1] * 1.4 * dt).clamp(-0.55, 0.95);
        } else if self.auto_orbit {
            self.yaw += dt * (0.14 + 0.08 * self.spin_boost.min(2.0));
        }
        // Keep camera strictly inside the monolith ring so background towers never pass in front of the view.
        self.distance = (self.distance + zoom_btn * 2.6 * dt).clamp(4.2, 6.4);
        self.apply_camera();

        self.click_recoil = (self.click_recoil - dt * 4.2).max(0.0);
        self.flash = (self.flash - dt * 3.5).max(0.0);
        self.spin_boost = (self.spin_boost - dt * 2.2).max(0.0);

        let evo_speed = (game.evolution_tier() as f32) * 0.10;
        let boost = 1.0
            + evo_speed
            + self.spin_boost * 0.65
            + if game.overdrive_timer > 0.0 { 1.3 } else { 0.0 }
            + if game.golden_bonus_timer > 0.0 { 1.5 } else { 0.0 };
        self.cube_spin += dt * boost;
        self.orb_phase += dt * (0.78 + 0.42 * self.spin_boost + if game.overdrive_timer > 0.0 { 1.1 } else { 0.0 });

        self.animate_centerpiece(t, game);
        self.animate_orbs(t, game);
        self.animate_monoliths(t, game);
        self.animate_golden_orb(t, game);
    }

    fn apply_camera(&mut self) {
        let p = self.pitch.clamp(-1.2, 1.2);
        let cp = cos(p);
        let sp = sin(p);
        let sy = sin(self.yaw);
        let cy = cos(self.yaw);

        self.target = CENTER;
        self.eye = [
            self.target[0] + self.distance * cp * sy,
            self.target[1] + self.distance * sp,
            self.target[2] + self.distance * cp * cy,
        ];
        set_camera(self.eye, self.target);
    }

    fn animate_centerpiece(&self, t: f32, game: &GameState) {
        let theme = game.theme();
        let evo = (game.evolution_tier() as f32) / 5.0;
        let hover_y = CENTER[1] + 0.10 * sin(t * 1.45);
        let pos = [CENTER[0], hover_y, CENTER[2]];

        let flash_clamped = self.flash.clamp(0.0, 1.0);
        let recoil = (self.click_recoil * self.click_recoil).min(1.2);
        let evo_scale = 1.0 + evo * 0.10;
        let pulse = evo_scale * (1.0 + 0.035 * sin(t * 2.4) + 0.15 * recoil);
        let gold_mix = if game.golden_bonus_timer > 0.0 {
            0.55 + 0.25 * sin(t * 7.0)
        } else {
            0.0
        };
        let over_mix = if game.overdrive_timer > 0.0 { 0.45 } else { 0.0 };

        let mut core_col = lerp_color(theme.core, MAGENTA, over_mix);
        core_col = lerp_color(core_col, YELLOW, gold_mix);
        core_col = with_alpha(
            lerp_color(core_col, WHITE, (flash_clamped * 0.72 + evo * 0.15).min(1.0)),
            0x80,
        );

        let star_col = with_alpha(lerp_color(core_col, WHITE, 0.22), 0x80);

        let mut mid_col = lerp_color(theme.outer, rgb(140, 96, 255), over_mix);
        mid_col = lerp_color(mid_col, ORANGE, gold_mix * 0.55);
        mid_col = with_alpha(lerp_color(mid_col, WHITE, flash_clamped * 0.45), 0x50);

        let glass_a = (0x1A as f32 + flash_clamped * 32.0 + evo * 8.0).clamp(22.0, 68.0) as u8;
        let glass_col = with_alpha(lerp_color(theme.core, WHITE, 0.4 + flash_clamped * 0.6), glass_a);

        let amb = 0.24 + evo * 0.06 + flash_clamped * 0.14 + (gold_mix + over_mix) * 0.08;
        set_ambient_light(amb, amb + 0.06, (amb + 0.24).min(0.68));

        // Solid inner crystal star (two locked opaque cubes at 45 deg offset) strictly enclosed by mid_crystal.
        let core_rot = [self.cube_spin * 0.92, self.cube_spin * 1.24, self.cube_spin * 0.65];
        set_pos(self.inner_heart, pos);
        set_rot(self.inner_heart, core_rot);
        set_scale(self.inner_heart, 0.37 * pulse);
        set_tint(self.inner_heart, core_col);

        set_pos(self.cross_prism, pos);
        set_rot(self.cross_prism, [core_rot[0] + 0.785, core_rot[1] + 0.785, core_rot[2]]);
        set_scale(self.cross_prism, 0.37 * pulse);
        set_tint(self.cross_prism, star_col);

        // Outer glass shell shares rotation with mid_crystal so the translucent shells never slice into each other.
        let shell_rot = [self.cube_spin * 0.48, self.cube_spin * 0.72, self.cube_spin * 0.31];
        set_pos(self.mid_crystal, pos);
        set_rot(self.mid_crystal, shell_rot);
        set_scale(self.mid_crystal, 0.72 * evo_scale * (1.0 + 0.10 * recoil));
        set_tint(self.mid_crystal, mid_col);

        set_pos(self.outer_glass, pos);
        set_rot(self.outer_glass, shell_rot);
        set_scale(self.outer_glass, 1.04 * evo_scale * (1.0 + 0.20 * recoil));
        set_tint(self.outer_glass, glass_col);
    }

    fn animate_orbs(&self, t: f32, game: &GameState) {
        let stride = core::f32::consts::TAU / (UPGRADE_COUNT as f32);
        let mut i = 0;
        while i < UPGRADE_COUNT {
            let owned = game.owned[i];
            let visible = owned > 0;
            set_visible(self.orbs[i], visible);
            if visible {
                let angle = self.orb_phase + (i as f32) * stride;
                let tilt = 0.45 * sin((i as f32) * 1.1 + self.orb_phase * 0.35);
                // Orbit strictly outside outer_glass corner radius (~1.80) so orbs never clip into the cube.
                let r = 2.08 + 0.14 * sin(t * 1.6 + (i as f32));
                let ox = CENTER[0] + r * cos(angle);
                let oz = CENTER[2] + r * sin(angle);
                let oy = CENTER[1] + 0.10 * sin(t * 1.45) + 0.65 * tilt * cos(angle * 2.0);

                let orb_scale = 0.14 + ((owned.min(25) as f32) * 0.0025);
                let orb_col = with_alpha(
                    scale_rgb(UPGRADES[i].color, 1.0 + self.flash.min(1.0) * 0.45),
                    0x80,
                );

                set_pos(self.orbs[i], [ox, oy, oz]);
                set_rot(self.orbs[i], [t * 2.1 + (i as f32), t * 1.7, 0.4]);
                set_scale(self.orbs[i], orb_scale * (1.0 + 0.18 * self.click_recoil.min(1.0)));
                set_tint(self.orbs[i], orb_col);
            }
            i += 1;
        }
    }

    fn animate_monoliths(&self, t: f32, game: &GameState) {
        // Full 360-degree PS2 skyline ring at PILLAR_RING_RADIUS with properly spaced opaque segments.
        let stride = core::f32::consts::TAU / (UPGRADE_COUNT as f32);
        let mut i = 0;
        while i < UPGRADE_COUNT {
            let owned = game.owned[i];
            let angle = (i as f32) * stride + 0.39;
            let radius = PILLAR_RING_RADIUS + if (i & 1) == 0 { 0.0 } else { 0.45 };
            let px = CENTER[0] + radius * sin(angle);
            let pz = CENTER[2] - radius * cos(angle);

            let growth = (owned as f32).min(40.0) / 40.0;
            // Unit cube side is 2 * seg_scale; stepping by 2.06 * seg_scale leaves a crisp gap with zero Z-fighting.
            let seg_scale = 0.34 + growth * 0.12;
            let seg_step = seg_scale * 2.06;
            let base_y = -4.25 + growth * 1.55 + 0.08 * sin(t * 0.9 + (i as f32));
            let selected_glow = if game.shop_open && game.selected == i { 0.35 } else { 0.0 };

            let mut seg = 0;
            while seg < PILLAR_SEGMENTS {
                let y = base_y + (seg as f32) * seg_step;
                let id = self.pillars[i][seg];
                set_pos(id, [px, y, pz]);
                set_rot(id, [0.0, -angle, 0.0]);
                set_scale(id, seg_scale);

                let base_dark = rgb(10, 20, 52);
                let glow = UPGRADES[i].color;
                let top_factor = ((seg + 1) as f32) / (PILLAR_SEGMENTS as f32);
                let owned_boost = if owned > 0 { 0.22 + growth * 0.65 } else { 0.06 };
                let mix = (owned_boost * top_factor + selected_glow).clamp(0.0, 1.0);
                let col = with_alpha(lerp_color(base_dark, glow, mix), 0x80);
                set_tint(id, col);
                seg += 1;
            }
            i += 1;
        }
    }

    fn animate_golden_orb(&mut self, t: f32, game: &GameState) {
        set_visible(self.golden_orb, game.golden_active);
        if !game.golden_active {
            return;
        }
        let a = t * 2.05;
        let gx = CENTER[0] + 2.35 * sin(a);
        let gy = CENTER[1] + 0.55 + 0.42 * sin(t * 3.4);
        let gz = CENTER[2] + 1.85 * cos(a * 0.85);
        self.golden_pos = [gx, gy, gz];
        set_pos(self.golden_orb, self.golden_pos);
        set_rot(self.golden_orb, [t * 2.4, t * 3.1, t * 1.7]);
        set_scale(self.golden_orb, 0.24 + 0.04 * sin(t * 9.0));
        set_tint(self.golden_orb, rgba(255, 228, 72, 0x80));
    }

    /// Projects an arbitrary 3D world point onto 2D screen pixels.
    pub fn project_point(&self, world: [f32; 3], sw: f32, sh: f32) -> Option<[f32; 2]> {
        let fx = self.target[0] - self.eye[0];
        let fy = self.target[1] - self.eye[1];
        let fz = self.target[2] - self.eye[2];
        let flen = sqrt_f32(fx * fx + fy * fy + fz * fz).max(1e-4);
        let fwd = [fx / flen, fy / flen, fz / flen];

        let rx0 = -fwd[2];
        let rz0 = fwd[0];
        let rlen = sqrt_f32(rx0 * rx0 + rz0 * rz0).max(1e-4);
        let right = [rx0 / rlen, 0.0, rz0 / rlen];

        let up = [
            right[1] * fwd[2] - right[2] * fwd[1],
            right[2] * fwd[0] - right[0] * fwd[2],
            right[0] * fwd[1] - right[1] * fwd[0],
        ];

        let rel = [
            world[0] - self.eye[0],
            world[1] - self.eye[1],
            world[2] - self.eye[2],
        ];
        let vx = rel[0] * right[0] + rel[1] * right[1] + rel[2] * right[2];
        let vy = rel[0] * up[0] + rel[1] * up[1] + rel[2] * up[2];
        let vz = rel[0] * fwd[0] + rel[1] * fwd[1] + rel[2] * fwd[2];
        if vz <= 0.20 {
            return None;
        }

        let aspect = (sw / sh.max(1.0)).max(0.5);
        let fy_scale = 1.0 / TAN_HALF_FOV;
        let fx_scale = fy_scale / aspect;
        let ndc_x = (vx * fx_scale) / vz;
        let ndc_y = (vy * fy_scale) / vz;
        Some([(ndc_x * 0.5 + 0.5) * sw, (0.5 - ndc_y * 0.5) * sh])
    }

    /// Projects the spinning crystal cube center onto 2D screen pixels.
    pub fn project_center(&self, sw: f32, sh: f32) -> [f32; 2] {
        self.project_point(CENTER, sw, sh)
            .unwrap_or([sw * 0.5, sh * 0.5])
    }

    /// Projects the active Golden Orb onto 2D screen pixels.
    pub fn project_golden(&self, game: &GameState, sw: f32, sh: f32) -> Option<[f32; 2]> {
        if !game.golden_active {
            return None;
        }
        self.project_point(self.golden_pos, sw, sh)
    }
}