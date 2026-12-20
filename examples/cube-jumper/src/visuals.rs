//! Cenario 3D atmosferico (monolitos OSDSYS, sombra 3D Z-tested, ceu estrelado, particulas e coordenacao dos rigs 3D).

use ps2::prelude::*;
use ps2::screen::BlendMode;

use crate::assets::GameAssets;
use crate::levels::{LevelDef, LevelLighting, MAX_MONOLITHS};
use crate::lighting::tex_tint;
use crate::models::{CheckpointAnchor, CheckpointTotemRig, GoalPortalRig};
use crate::physics::ShadowHit;

pub use crate::models::spawn_faceted_gem;

const MAX_SPARKS: usize = 48;
const STAR_COUNT: usize = 28;

#[derive(Clone, Copy)]
struct MonolithSlot {
    id: EntityId,
    active: bool,
    base_pos: [f32; 3],
    phase: f32,
}

pub struct VisualRig {
    goal: GoalPortalRig,
    checkpoints: CheckpointTotemRig,
    shadow_plane: EntityId,
    monoliths: [MonolithSlot; MAX_MONOLITHS],
}

impl VisualRig {
    pub fn init(assets: &GameAssets) -> Self {
        let goal = GoalPortalRig::init(assets);
        let checkpoints = CheckpointTotemRig::init(assets);

        let shadow_plane = Entity::plane([0.0, -50.0, 0.0], [1.0, 1.0])
            .material(assets.shadow_material())
            .tint(rgba(128, 128, 128, 0x58))
            .visible(false)
            .spawn();

        let mut monoliths = [MonolithSlot {
            id: shadow_plane,
            active: false,
            base_pos: [0.0; 3],
            phase: 0.0,
        }; MAX_MONOLITHS];
        let mut i = 0;
        while i < MAX_MONOLITHS {
            let id = Entity::cube([0.0, -60.0, 0.0], 1.0)
                .material(assets.monolith_material())
                .tint(tex_tint(WHITE))
                .visible(false)
                .spawn();
            monoliths[i] = MonolithSlot {
                id,
                active: false,
                base_pos: [0.0; 3],
                phase: 0.0,
            };
            i += 1;
        }

        Self {
            goal,
            checkpoints,
            shadow_plane,
            monoliths,
        }
    }

    pub fn load_level(&mut self, def: &LevelDef, checkpoint_anchors: &[CheckpointAnchor]) {
        self.checkpoints.load_anchors(checkpoint_anchors);
        self.shadow_plane.set_visible(false);

        let mut i = 0;
        while i < MAX_MONOLITHS {
            if i < def.monoliths.len() {
                let spec = def.monoliths[i];
                let slot = &mut self.monoliths[i];
                slot.active = true;
                slot.base_pos = spec.pos;
                slot.phase = spec.phase;
                slot.id.update(|e| {
                    e.visible(true)
                        .pos(spec.pos)
                        .scale_xyz(spec.scale_xyz)
                        .rot([0.0, spec.phase * 0.4, 0.0])
                        .tint(tex_tint(spec.color));
                });
            } else {
                self.monoliths[i].active = false;
                self.monoliths[i].id.set_visible(false);
            }
            i += 1;
        }
    }

    pub fn update(
        &self,
        t: f32,
        goal_pos: [f32; 3],
        active_checkpoint_top: Option<[f32; 3]>,
        shadow: Option<&ShadowHit>,
    ) {
        self.goal.update(t, goal_pos);
        self.checkpoints.update(t, active_checkpoint_top);

        // Sombra 3D real Z-tested (sem vazar sobre blocos proximos nem deformar na quina).
        if let Some(sh) = shadow {
            let alpha = (92.0 - sh.height * 10.5).clamp(24.0, 92.0) as u8;
            self.shadow_plane.update(|e| {
                e.visible(true)
                    .pos([sh.clamped_x, sh.ground_y + 0.025, sh.clamped_z])
                    .scale_xyz([sh.radius, 1.0, sh.radius])
                    .tint(rgba(128, 128, 128, alpha));
            });
        } else {
            self.shadow_plane.set_visible(false);
        }

        // Flutuacao lenta dos monolitos monumentais ao fundo.
        let mut i = 0;
        while i < MAX_MONOLITHS {
            let m = self.monoliths[i];
            if m.active {
                let dy = 0.55 * sin(t * 0.42 + m.phase);
                set_pos(m.id, [m.base_pos[0], m.base_pos[1] + dy, m.base_pos[2]]);
            }
            i += 1;
        }
    }
}

#[derive(Clone, Copy)]
struct Spark {
    active: bool,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
    max_life: f32,
    size: f32,
    color: Rgba32,
}

impl Spark {
    const EMPTY: Self = Self {
        active: false,
        x: 0.0,
        y: 0.0,
        vx: 0.0,
        vy: 0.0,
        life: 0.0,
        max_life: 1.0,
        size: 3.5,
        color: WHITE,
    };
}

pub struct SparkFx {
    sparks: [Spark; MAX_SPARKS],
    rng: Rng32,
}

impl SparkFx {
    pub const fn new(seed: u32) -> Self {
        Self {
            sparks: [Spark::EMPTY; MAX_SPARKS],
            rng: Rng32::new(seed),
        }
    }

    pub fn burst(&mut self, origin: [f32; 2], count: usize, color: Rgba32, size: f32) {
        let mut n = 0;
        for sp in &mut self.sparks {
            if sp.active {
                continue;
            }
            let ang = self.rng.next_f32() * core::f32::consts::TAU;
            let spd = 46.0 + self.rng.next_f32() * 108.0;
            let life = 0.24 + self.rng.next_f32() * 0.28;
            *sp = Spark {
                active: true,
                x: origin[0],
                y: origin[1],
                vx: cos(ang) * spd,
                vy: sin(ang) * spd - 22.0,
                life,
                max_life: life,
                size,
                color,
            };
            n += 1;
            if n >= count {
                break;
            }
        }
    }

    pub fn update(&mut self, dt: f32) {
        for sp in &mut self.sparks {
            if !sp.active {
                continue;
            }
            sp.life -= dt;
            if sp.life <= 0.0 {
                sp.active = false;
                continue;
            }
            sp.x += sp.vx * dt;
            sp.y += sp.vy * dt;
            sp.vy += 128.0 * dt;
        }
    }

    pub fn draw(&self) {
        Draw::batch(|d| {
            for sp in &self.sparks {
                if !sp.active {
                    continue;
                }
                let fade = (sp.life / sp.max_life).clamp(0.0, 1.0);
                let sz = sp.size * (0.35 + 0.65 * fade);
                let col = sp.color.with_alpha((fade * 114.0) as u8);
                let quad = [
                    [sp.x, sp.y - sz],
                    [sp.x + sz, sp.y],
                    [sp.x, sp.y + sz],
                    [sp.x - sz, sp.y],
                ];
                d.quad(quad, [col; 4], BlendMode::Additive);
            }
        });
    }
}

/// Desenha ceu atmosferico em 2 faixas de gradiente + estrelas em paralaxe ligadas ao `cam_yaw`.
pub fn draw_sky_backdrop(lcfg: LevelLighting, cam_yaw: f32, cam_pitch: f32, t: f32, sw: f32, sh: f32) {
    set_clear_color(lcfg.sky_top);
    let mid_y = sh * 0.56;
    let yaw_shift = (cam_yaw / core::f32::consts::TAU) * sw * 1.4;
    let pitch_shift = (cam_pitch - 0.36) * 58.0;

    Draw::batch(|d| {
        d.rect_gradient(0.0, 0.0, sw, mid_y, lcfg.sky_top, lcfg.sky_mid)
            .rect_gradient(0.0, mid_y, sw, sh - mid_y, lcfg.sky_mid, lcfg.sky_bottom);

        let mut i = 0usize;
        while i < STAR_COUNT {
            let h1 = ((i as u32).wrapping_mul(2654435761) ^ 0x5A17_31C9) as f32 / 4294967295.0;
            let h2 = ((i as u32).wrapping_mul(2246822519) ^ 0x9E37_79B9) as f32 / 4294967295.0;
            let mut sx = (h1 * sw - yaw_shift * (0.35 + 0.45 * (i % 3) as f32)) % sw;
            if sx < 0.0 {
                sx += sw;
            }
            let sy = (h2 * (sh * 0.62) + pitch_shift).clamp(8.0, sh * 0.72);
            let twinkle = 0.45 + 0.55 * sin(t * (1.8 + h1 * 3.2) + (i as f32) * 1.7);
            let alpha = (28.0 + twinkle * 68.0) as u8;
            let sz = if i % 5 == 0 { 2.6 } else { 1.6 };
            let col = rgba(210, 236, 255, alpha);
            let quad = [
                [sx, sy - sz],
                [sx + sz, sy],
                [sx, sy + sz],
                [sx - sz, sy],
            ];
            d.quad(quad, [col; 4], BlendMode::Additive);
            i += 1;
        }
    });
}
