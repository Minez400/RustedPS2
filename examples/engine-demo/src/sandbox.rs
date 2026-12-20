//! Interactive 3D arena showcasing RustedPS2 Phase 1 + Phase 2 systems:
//! primitives, materials, fog, point lights, planar shadows, AABB physics, triggers, FollowCamera, and RenderTarget PIP.

use ps2::prelude::*;

pub const SAVE_SLOT_ID: &str = "BASCUS-99100DEMO";
pub const SAVE_VERSION: u16 = 1;

pub struct Sandbox {
    pub player: EntityId,
    pub light_orb: EntityId,
    pub beacon: EntityId,
    pub crystal: EntityId,
    pub wire_ring: EntityId,
    pub follow_cam: FollowCamera,
    pub player_yaw: f32,
    pub vel_y: f32,
    pub grounded: bool,
    pub score: u32,
    pub beacon_idx: usize,
    pub time: f32,
    pub fog_on: bool,
    pub shadow_mode_idx: usize, // 0=Alpha, 1=Darken, 2=Off
    pub show_colliders: bool,
    pub pip_enabled: bool,
    pub drone_on: bool,
    pub muted: bool,
    pub pip_rt: Option<RenderTarget>,
    pub save_status: &'static str,
}

const BEACON_SPOTS: [[f32; 3]; 4] = [
    [4.2, 0.7, 3.5],
    [-4.4, 0.7, 3.2],
    [-4.0, 0.7, -3.8],
    [4.5, 0.7, -3.5],
];

impl Sandbox {
    pub fn init() -> Self {
        set_clear_color(rgb(14, 22, 42));
        set_auto_sort_transparency(true);
        set_ambient_light(0.24, 0.28, 0.36);
        set_directional_light(0, [-0.45, 0.85, 0.35], rgb(245, 240, 225), 0.72);
        set_shadow_light_dir([0.38, -0.90, 0.24]);

        // Arena floor + boundary walls with solid AABB colliders
        let floor = spawn_plane([0.0, 0.0, 0.0], [18.0, 18.0], rgb(56, 76, 112));
        set_collider(floor, Collider::Solid { half_extents: [9.0, 0.25, 9.0] });

        for &(pos, size) in &[
            ([0.0, 1.0, -8.5], [17.0, 2.0, 0.8]),
            ([0.0, 1.0, 8.5], [17.0, 2.0, 0.8]),
            ([-8.5, 1.0, 0.0], [0.8, 2.0, 17.0]),
            ([8.5, 1.0, 0.0], [0.8, 2.0, 17.0]),
            ([-3.0, 0.9, -1.5], [1.6, 1.8, 1.6]),
            ([3.2, 0.65, 1.2], [2.0, 1.3, 1.2]),
        ] {
            let wall = spawn_box(pos, size, rgb(92, 118, 158));
            set_cast_shadow(wall, true);
            set_collider(
                wall,
                Collider::Solid {
                    half_extents: [size[0] * 0.5, size[1] * 0.5, size[2] * 0.5],
                },
            );
        }

        // Decorative pillars (cylinders) & wireframe showcase cube
        for &(px, pz) in &[(-5.6, -5.6), (5.6, -5.6), (-5.6, 5.6), (5.6, 5.6)] {
            let col = spawn_cylinder([px, 1.5, pz], 0.5, 3.0, rgb(125, 160, 205));
            set_cast_shadow(col, true);
            set_collider(col, Collider::Solid { half_extents: [0.5, 1.5, 0.5] });
        }

        let wire_ring = spawn_box([0.0, 2.4, -4.5], [1.5, 1.5, 1.5], CYAN);
        set_material(wire_ring, Material::Wireframe);

        let crystal = spawn_sphere([0.0, 1.25, 0.0], 0.85, rgba(110, 225, 255, 0x4C));
        set_cast_shadow(crystal, true);

        let light_orb = spawn_sphere([2.4, 2.4, 0.0], 0.28, rgb(255, 215, 115));
        set_material(light_orb, Material::Emissive);

        let beacon = spawn_sphere(BEACON_SPOTS[0], 0.45, YELLOW);
        set_material(beacon, Material::Emissive);
        set_collider(beacon, Collider::Trigger { half_extents: [0.65, 0.65, 0.65] });

        let player = spawn_box([0.0, 0.65, 4.2], [0.9, 1.1, 0.9], rgb(95, 220, 255));
        set_cast_shadow(player, true);
        set_collider(player, Collider::Solid { half_extents: [0.45, 0.55, 0.45] });

        let mut follow_cam = FollowCamera::new([0.0, 2.8, 5.4]).with_look_offset([0.0, 0.6, 0.0]);
        follow_cam.snap([0.0, 0.65, 4.2], 0.0);

        let mut sb = Self {
            player,
            light_orb,
            beacon,
            crystal,
            wire_ring,
            follow_cam,
            player_yaw: 0.0,
            vel_y: 0.0,
            grounded: true,
            score: 0,
            beacon_idx: 0,
            time: 0.0,
            fog_on: true,
            shadow_mode_idx: 0,
            show_colliders: false,
            pip_enabled: true,
            drone_on: false,
            muted: false,
            pip_rt: RenderTarget::alloc(128, 96).ok(),
            save_status: "Ready",
        };
        sb.apply_visual_settings();
        sb.load_progress();
        sb
    }

    pub fn apply_visual_settings(&mut self) {
        if self.fog_on {
            set_fog(rgb(14, 22, 42), 9.0, 28.0);
        } else {
            disable_fog();
        }
        match self.shadow_mode_idx {
            0 => set_shadow_plane(0.02, 0.42, ShadowMode::Alpha),
            1 => set_shadow_plane(0.02, 0.48, ShadowMode::Darken),
            _ => disable_shadows(),
        }
        Debug::draw_colliders(self.show_colliders);
        Synth::set_muted(self.muted);
        Synth::set_ambient_drone(self.drone_on, 0.14);
    }

    pub fn rebuild_pip_target(&mut self) {
        self.pip_rt = RenderTarget::alloc(128, 96).ok();
    }

    pub fn save_progress(&mut self) {
        let payload = self.score.to_le_bytes();
        self.save_status = match save_slot(SAVE_SLOT_ID, SAVE_VERSION, &payload) {
            Ok(SaveBackend::Mc0) => "Saved mc0:",
            Ok(SaveBackend::Mc1) => "Saved mc1:",
            Ok(SaveBackend::Host) => "Saved host:",
            Err(_) => "Save failed",
        };
        Synth::play(SynthPreset::Confirm);
    }

    pub fn load_progress(&mut self) {
        let mut buf = [0u8; 4];
        self.save_status = match load_slot(SAVE_SLOT_ID, SAVE_VERSION, &mut buf) {
            Ok((4, backend)) => {
                self.score = u32::from_le_bytes(buf);
                match backend {
                    SaveBackend::Mc0 => "Loaded mc0:",
                    SaveBackend::Mc1 => "Loaded mc1:",
                    SaveBackend::Host => "Loaded host:",
                }
            }
            Ok(_) => "Empty save",
            Err(SaveError::NotFound) => "No save yet",
            Err(_) => "Load error",
        };
    }

    pub fn step(&mut self, dt: f32, menu_open: bool) {
        self.time += dt;
        let orb_pos = Vec3::new(cos(self.time * 1.1) * 3.4, 2.3 + sin(self.time * 2.0) * 0.45, sin(self.time * 1.1) * 3.4);
        set_pos(self.light_orb, orb_pos);
        set_point_light(1, orb_pos, rgb(255, 205, 115), 1.35, 9.5);

        rotate(self.crystal, 0.35 * dt, 0.85 * dt, 0.0);
        rotate(self.wire_ring, 0.55 * dt, -0.95 * dt, 0.25 * dt);
        let b_base = BEACON_SPOTS[self.beacon_idx];
        set_pos(self.beacon, [b_base[0], b_base[1] + sin(self.time * 3.4) * 0.18, b_base[2]]);

        let p = pad(0);
        let mut sprinting = false;
        if !menu_open {
            let stick = analog_curve(p.left_stick(), 0.14, 1.6);
            let mv_x = if abs(stick[0]) > 0.01 { stick[0] } else { p.move_axis()[0] };
            let mv_y = if abs(stick[1]) > 0.01 { stick[1] } else { p.move_axis()[1] };

            let rstick = p.right_stick_deadzone(0.18);
            let turn = rstick[0]
                + (if p.down(Btn::R1) { 1.0 } else { 0.0 })
                - (if p.down(Btn::L1) { 1.0 } else { 0.0 });
            self.player_yaw -= turn * 2.1 * dt;

            sprinting = p.down(Btn::Square);
            let speed = if sprinting { 7.6 } else { 4.8 };
            let cy = cos(self.player_yaw);
            let sy = sin(self.player_yaw);
            let fwd = Vec3::new(-sy, 0.0, -cy);
            let right = Vec3::new(cy, 0.0, -sy);
            let move_xz = (right * mv_x + fwd * (-mv_y)) * (speed * dt);

            if self.grounded && p.just_pressed(Btn::Cross) {
                self.vel_y = 7.4;
                self.grounded = false;
                Synth::play(SynthPreset::Jump);
            }
            self.vel_y = (self.vel_y - 18.5 * dt).max(-16.0);

            let slide = move_and_slide(self.player, [move_xz.x, self.vel_y * dt, move_xz.z]);
            self.grounded = slide.grounded;
            if slide.grounded || slide.ceiling {
                self.vel_y = 0.0;
            }
            if slide.triggers.contains(&Some(self.beacon)) {
                self.score = self.score.saturating_add(1);
                self.beacon_idx = (self.beacon_idx + 1) % BEACON_SPOTS.len();
                let next_b = BEACON_SPOTS[self.beacon_idx];
                set_pos(self.beacon, next_b);
                Synth::play(SynthPreset::Coin);
                p.rumble_pulse(false, 180, 0.12);
            }
            set_rot(self.player, [0.0, self.player_yaw, 0.0]);
        }

        self.follow_cam.set_fov_target(if sprinting { 70.0 } else { 60.0 });
        if let Some(pos) = get_pos(self.player) {
            self.follow_cam
                .update_ignoring(pos, self.player_yaw, dt, true, self.player);
        }
    }

    pub fn render_scene_and_pip(&self) {
        draw_scene();
        if self.pip_enabled {
            if let Some(rt) = self.pip_rt {
                if let Some(ppos) = get_pos(self.player) {
                    rt.render(|| {
                        draw_rect(0.0, 0.0, 128.0, 96.0, rgb(10, 18, 34));
                        set_camera([ppos[0], 11.5, ppos[2] + 0.4], ppos);
                        draw_scene();
                    });
                }
            }
        }
    }
}
