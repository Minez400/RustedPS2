//! Fase 3: Monolito OSDSYS (Violeta / Dourado Cósmico).

use ps2::prelude::{rgb, Rgba32};

use super::{LevelDef, LevelLighting, MedalTargets, MonolithSpec, PlatformSpec};

const C_BASE: Rgba32 = rgb(136, 112, 236);
const C_STEP: Rgba32 = rgb(168, 134, 255);
const C_HUB: Rgba32 = rgb(148, 122, 248);
const C_CRUMBLE: Rgba32 = rgb(255, 224, 208);
const C_MOVE: Rgba32 = rgb(232, 198, 255);
const C_BOUNCE: Rgba32 = rgb(224, 255, 236);
const C_GOAL: Rgba32 = rgb(255, 246, 206);

const PLATFORMS: &[PlatformSpec] = &[
    PlatformSpec::solid(-1.4, 0.0, -1.4, 1.4, C_BASE),
    PlatformSpec::solid(1.4, 0.0, -1.4, 1.4, C_BASE),
    PlatformSpec::solid(-1.4, 0.0, 1.4, 1.4, C_BASE),
    PlatformSpec::solid(1.4, 0.0, 1.4, 1.4, C_BASE),
    // Ato 1: subida em espiral com trampolim para o Checkpoint 1
    PlatformSpec::solid(4.2, 0.8, 0.0, 1.0, C_STEP),
    PlatformSpec::crumble(5.0, 1.7, -2.8, 0.95, C_CRUMBLE),
    PlatformSpec::solid(3.2, 2.6, -5.2, 1.0, C_STEP),
    PlatformSpec::bounce(0.0, 3.2, -5.8, 0.82, C_BOUNCE),
    PlatformSpec::checkpoint(-4.4, 6.4, -4.2, 1.35, C_HUB),
    PlatformSpec::solid(-5.2, 6.4, -1.5, 1.35, C_HUB),
    // Ato 2: anel externo móvel + elevador vertical até o Checkpoint 2
    PlatformSpec::crumble(-5.0, 7.2, 1.6, 0.95, C_CRUMBLE),
    PlatformSpec::moving([-3.0, 8.0, 4.2], 1.0, [1.0, 0.0, 0.0], 1.3, 1.32, 0.0, C_MOVE),
    PlatformSpec::crumble(0.4, 8.8, 5.2, 0.95, C_CRUMBLE),
    PlatformSpec::moving([3.8, 10.6, 4.4], 1.1, [0.0, 1.0, 0.0], 1.8, 1.22, 0.0, C_MOVE),
    PlatformSpec::checkpoint(5.2, 12.6, 0.8, 1.35, C_HUB),
    PlatformSpec::solid(5.2, 12.6, -1.9, 1.35, C_HUB),
    PlatformSpec::bounce(5.2, 12.95, -1.9, 0.78, C_BOUNCE),
    // Ato 3: passarela cósmica + salto triunfal ao Altar Dourado no topo
    PlatformSpec::solid(2.2, 16.0, -4.8, 1.05, C_STEP),
    PlatformSpec::crumble(-1.0, 16.6, -5.4, 0.95, C_CRUMBLE),
    PlatformSpec::moving([-4.0, 17.2, -3.6], 1.0, [0.0, 0.0, 1.0], 1.4, 1.35, 0.8, C_MOVE),
    PlatformSpec::solid(-4.2, 18.0, 0.4, 1.0, C_STEP),
    PlatformSpec::bounce(-2.6, 18.4, 3.2, 0.82, C_BOUNCE),
    PlatformSpec::goal_pad(-1.3, 21.6, -1.3, 1.35, C_GOAL),
    PlatformSpec::goal_pad(1.3, 21.6, -1.3, 1.35, C_GOAL),
    PlatformSpec::goal_pad(-1.3, 21.6, 1.3, 1.35, C_GOAL),
    PlatformSpec::goal_pad(1.3, 21.6, 1.3, 1.35, C_GOAL),
];

const CRYSTALS: &[[f32; 3]] = &[
    [5.0, 2.75, -2.8],
    [0.0, 6.2, -5.2],
    [-5.0, 8.25, 1.6],
    [0.4, 9.85, 5.2],
    [3.8, 13.0, 4.4],
    [2.2, 17.15, -4.8],
    [-1.0, 17.7, -5.4],
    [-4.2, 19.05, 0.4],
];

const MONOLITHS: &[MonolithSpec] = &[
    MonolithSpec { pos: [-12.5, 4.0, -10.5], scale_xyz: [1.6, 16.0, 1.6], color: rgb(186, 146, 255), phase: 0.2 },
    MonolithSpec { pos: [12.5, 6.0, -10.0], scale_xyz: [1.6, 17.0, 1.6], color: rgb(198, 152, 255), phase: 1.4 },
    MonolithSpec { pos: [13.0, 10.0, 10.5], scale_xyz: [1.8, 19.0, 1.8], color: rgb(210, 164, 255), phase: 2.5 },
    MonolithSpec { pos: [-13.0, 12.0, 11.0], scale_xyz: [1.8, 18.0, 1.8], color: rgb(192, 148, 255), phase: 3.7 },
    MonolithSpec { pos: [0.0, 15.0, -15.5], scale_xyz: [2.1, 21.0, 2.1], color: rgb(224, 186, 255), phase: 4.9 },
    MonolithSpec { pos: [0.0, 16.0, 15.5], scale_xyz: [2.1, 20.0, 2.1], color: rgb(220, 180, 255), phase: 5.8 },
];

pub const LEVEL: LevelDef = LevelDef {
    name: "3. Monolito OSDSYS",
    subtitle: "Escalada cosmica ate o altar dourado",
    spawn: [0.0, 0.56, 1.2],
    spawn_yaw: core::f32::consts::PI,
    fall_y: -8.5,
    goal: [0.0, 22.95, 0.0],
    medals: MedalTargets {
        gold_secs: 48.0,
        silver_secs: 68.0,
        bronze_secs: 98.0,
    },
    lighting: LevelLighting {
        sky_top: rgb(12, 8, 36),
        sky_mid: rgb(32, 18, 74),
        sky_bottom: rgb(62, 30, 114),
        fog_color: rgb(50, 24, 96),
        fog_near: 15.0,
        fog_far: 54.0,
        ambient: [0.46, 0.42, 0.58],
        key_dir: [-0.42, 0.86, -0.35],
        key_col: rgb(255, 238, 204),
        key_int: 0.74,
        rim_dir: [0.68, 0.28, 0.65],
        rim_col: rgb(212, 148, 255),
        rim_int: 0.44,
    },
    platforms: PLATFORMS,
    crystals: CRYSTALS,
    monoliths: MONOLITHS,
};
