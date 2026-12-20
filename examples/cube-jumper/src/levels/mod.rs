//! Registro modular das fases de Cube Jumper (`src/levels/`).
//! Para adicionar uma nova fase, crie `levelN.rs` e inclua em `LEVELS`.

mod level1;
mod level2;
mod level3;

use ps2::prelude::Rgba32;

pub const LEVEL_COUNT: usize = 3;
pub const MAX_PLATFORMS: usize = 36;
pub const MAX_CRYSTALS: usize = 10;
pub const MAX_MONOLITHS: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlatformKind {
    Solid,
    Checkpoint,
    Bounce,
    Moving,
    Crumble,
}

#[derive(Clone, Copy)]
pub struct PlatformSpec {
    pub cx: f32,
    pub top_y: f32,
    pub cz: f32,
    pub half: f32,
    pub kind: PlatformKind,
    pub is_goal_pad: bool,
    pub move_axis: [f32; 3],
    pub move_amp: f32,
    pub move_speed: f32,
    pub move_phase: f32,
    pub color: Rgba32,
}

impl PlatformSpec {
    pub(crate) const fn solid(cx: f32, top_y: f32, cz: f32, half: f32, color: Rgba32) -> Self {
        Self {
            cx,
            top_y,
            cz,
            half,
            kind: PlatformKind::Solid,
            is_goal_pad: false,
            move_axis: [0.0; 3],
            move_amp: 0.0,
            move_speed: 0.0,
            move_phase: 0.0,
            color,
        }
    }

    pub(crate) const fn goal_pad(cx: f32, top_y: f32, cz: f32, half: f32, color: Rgba32) -> Self {
        Self {
            is_goal_pad: true,
            ..Self::solid(cx, top_y, cz, half, color)
        }
    }

    pub(crate) const fn checkpoint(cx: f32, top_y: f32, cz: f32, half: f32, color: Rgba32) -> Self {
        Self {
            kind: PlatformKind::Checkpoint,
            ..Self::solid(cx, top_y, cz, half, color)
        }
    }

    pub(crate) const fn bounce(cx: f32, top_y: f32, cz: f32, half: f32, color: Rgba32) -> Self {
        Self {
            kind: PlatformKind::Bounce,
            ..Self::solid(cx, top_y, cz, half, color)
        }
    }

    pub(crate) const fn crumble(cx: f32, top_y: f32, cz: f32, half: f32, color: Rgba32) -> Self {
        Self {
            kind: PlatformKind::Crumble,
            ..Self::solid(cx, top_y, cz, half, color)
        }
    }

    pub(crate) const fn moving(
        pos: [f32; 3],
        half: f32,
        move_axis: [f32; 3],
        move_amp: f32,
        move_speed: f32,
        move_phase: f32,
        color: Rgba32,
    ) -> Self {
        Self {
            kind: PlatformKind::Moving,
            move_axis,
            move_amp,
            move_speed,
            move_phase,
            ..Self::solid(pos[0], pos[1], pos[2], half, color)
        }
    }
}

/// Pilar/monolito monumental decorativo emergindo da fog ao fundo (estilo boot PS2 OSDSYS).
#[derive(Clone, Copy)]
pub struct MonolithSpec {
    pub pos: [f32; 3],
    pub scale_xyz: [f32; 3],
    pub color: Rgba32,
    pub phase: f32,
}

#[derive(Clone, Copy)]
pub struct LevelLighting {
    pub sky_top: Rgba32,
    pub sky_mid: Rgba32,
    pub sky_bottom: Rgba32,
    pub fog_color: Rgba32,
    pub fog_near: f32,
    pub fog_far: f32,
    pub ambient: [f32; 3],
    pub key_dir: [f32; 3],
    pub key_col: Rgba32,
    pub key_int: f32,
    pub rim_dir: [f32; 3],
    pub rim_col: Rgba32,
    pub rim_int: f32,
}

#[derive(Clone, Copy)]
pub struct MedalTargets {
    pub gold_secs: f32,
    pub silver_secs: f32,
    pub bronze_secs: f32,
}

impl MedalTargets {
    /// Retorna `3 = OURO`, `2 = PRATA`, `1 = BRONZE`, `0 = NENHUMA`.
    pub fn evaluate(&self, elapsed: f32) -> u8 {
        if elapsed <= 0.0 || elapsed > self.bronze_secs {
            0
        } else if elapsed <= self.gold_secs {
            3
        } else if elapsed <= self.silver_secs {
            2
        } else {
            1
        }
    }
}

#[derive(Clone, Copy)]
pub struct LevelDef {
    pub name: &'static str,
    pub subtitle: &'static str,
    pub spawn: [f32; 3],
    pub spawn_yaw: f32,
    pub fall_y: f32,
    pub goal: [f32; 3],
    pub medals: MedalTargets,
    pub lighting: LevelLighting,
    pub platforms: &'static [PlatformSpec],
    pub crystals: &'static [[f32; 3]],
    pub monoliths: &'static [MonolithSpec],
}

pub const LEVELS: [LevelDef; LEVEL_COUNT] = [level1::LEVEL, level2::LEVEL, level3::LEVEL];
