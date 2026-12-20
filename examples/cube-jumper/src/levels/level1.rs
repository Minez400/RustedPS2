//! Fase 1: Ilhas de Cristal (Azul PS2 Luminoso).

use ps2::prelude::{rgb, Rgba32};

use super::{LevelDef, LevelLighting, MedalTargets, MonolithSpec, PlatformSpec};

const C_START: Rgba32 = rgb(104, 174, 255);
const C_STEP: Rgba32 = rgb(124, 206, 255);
const C_HUB: Rgba32 = rgb(94, 150, 245);
const C_CRATE: Rgba32 = rgb(148, 206, 255);
const C_CRUMBLE: Rgba32 = rgb(255, 224, 204);
const C_MOVE: Rgba32 = rgb(196, 244, 255);
const C_BOUNCE: Rgba32 = rgb(224, 255, 232);
const C_HIGH: Rgba32 = rgb(164, 144, 255);
const C_STAIR: Rgba32 = rgb(188, 158, 255);
const C_ELEV: Rgba32 = rgb(232, 186, 255);
const C_PREC: Rgba32 = rgb(255, 198, 142);
const C_GOAL: Rgba32 = rgb(255, 244, 206);

const PLATFORMS: &[PlatformSpec] = &[
    PlatformSpec::solid(-1.5, 0.0, -1.5, 1.5, C_START),
    PlatformSpec::solid(1.5, 0.0, -1.5, 1.5, C_START),
    PlatformSpec::solid(-1.5, 0.0, 1.5, 1.5, C_START),
    PlatformSpec::solid(1.5, 0.0, 1.5, 1.5, C_START),
    PlatformSpec::solid(0.0, 0.35, -5.0, 1.05, C_STEP),
    PlatformSpec::solid(1.5, 0.80, -7.8, 1.0, C_STEP),
    PlatformSpec::solid(0.0, 1.25, -10.6, 1.0, C_STEP),
    PlatformSpec::checkpoint(-1.4, 1.4, -13.8, 1.4, C_HUB),
    PlatformSpec::checkpoint(1.4, 1.4, -13.8, 1.4, C_HUB),
    PlatformSpec::solid(-1.4, 1.4, -16.6, 1.4, C_HUB),
    PlatformSpec::solid(1.4, 1.4, -16.6, 1.4, C_HUB),
    PlatformSpec::solid(-1.5, 2.6, -15.2, 0.65, C_CRATE),
    PlatformSpec::solid(1.5, 2.6, -16.6, 0.65, C_CRATE),
    // Desvio de risco/recompensa (bloco magmático + ilha elevada com cristal bônus)
    PlatformSpec::crumble(-5.0, 2.0, -15.2, 0.85, C_CRUMBLE),
    PlatformSpec::solid(-7.8, 2.85, -17.2, 0.9, C_HIGH),
    // Travessia móvel para Hub 2 + trampolim
    PlatformSpec::moving([6.8, 1.6, -15.2], 1.1, [1.0, 0.0, 0.0], 2.0, 1.28, 0.0, C_MOVE),
    PlatformSpec::checkpoint(12.1, 1.7, -15.2, 1.35, C_HUB),
    PlatformSpec::solid(14.8, 1.7, -15.2, 1.35, C_HUB),
    PlatformSpec::bounce(14.8, 2.05, -15.2, 0.74, C_BOUNCE),
    // Platô superior + escadaria fluida em arco
    PlatformSpec::checkpoint(14.8, 5.2, -10.4, 1.4, C_HIGH),
    PlatformSpec::solid(14.8, 5.2, -7.6, 1.4, C_HIGH),
    PlatformSpec::solid(11.6, 5.85, -6.2, 0.95, C_STAIR),
    PlatformSpec::solid(8.6, 6.45, -5.4, 0.95, C_STAIR),
    PlatformSpec::solid(5.6, 7.05, -6.4, 0.95, C_STAIR),
    PlatformSpec::solid(2.8, 7.65, -7.8, 0.95, C_STAIR),
    PlatformSpec::moving([0.4, 9.15, -9.0], 1.1, [0.0, 1.0, 0.0], 1.5, 1.22, 0.0, C_ELEV),
    PlatformSpec::solid(0.4, 10.65, -12.1, 0.92, C_PREC),
    PlatformSpec::solid(0.4, 10.95, -15.0, 0.92, C_PREC),
    // Altar da Meta
    PlatformSpec::goal_pad(-1.0, 11.0, -18.0, 1.4, C_GOAL),
    PlatformSpec::goal_pad(1.8, 11.0, -18.0, 1.4, C_GOAL),
    PlatformSpec::goal_pad(-1.0, 11.0, -20.8, 1.4, C_GOAL),
    PlatformSpec::goal_pad(1.8, 11.0, -20.8, 1.4, C_GOAL),
];

const CRYSTALS: &[[f32; 3]] = &[
    [0.0, 1.0, -1.8],
    [1.5, 1.80, -7.8],
    [-1.5, 3.55, -15.2],
    [-5.0, 3.05, -15.2],
    [-7.8, 3.90, -17.2],
    [6.8, 2.85, -15.2],
    [14.8, 6.15, -12.8],
    [8.6, 7.50, -5.4],
    [0.4, 11.70, -9.0],
];

const MONOLITHS: &[MonolithSpec] = &[
    MonolithSpec { pos: [-11.5, -2.0, -9.0], scale_xyz: [1.5, 11.0, 1.5], color: rgb(140, 185, 255), phase: 0.0 },
    MonolithSpec { pos: [10.5, -3.0, -2.5], scale_xyz: [1.3, 9.5, 1.3], color: rgb(128, 175, 245), phase: 1.2 },
    MonolithSpec { pos: [-10.0, 2.0, -25.0], scale_xyz: [1.8, 14.0, 1.8], color: rgb(156, 195, 255), phase: 2.1 },
    MonolithSpec { pos: [21.0, 1.0, -19.0], scale_xyz: [1.6, 13.0, 1.6], color: rgb(150, 165, 255), phase: 3.4 },
    MonolithSpec { pos: [19.5, 4.0, -4.5], scale_xyz: [1.4, 11.5, 1.4], color: rgb(164, 178, 255), phase: 4.5 },
    MonolithSpec { pos: [0.5, 5.0, -29.5], scale_xyz: [2.2, 16.0, 2.2], color: rgb(172, 206, 255), phase: 5.2 },
];

pub const LEVEL: LevelDef = LevelDef {
    name: "1. Ilhas de Cristal",
    subtitle: "Salto duplo, trampolim e elevador no arquipelago azul",
    spawn: [0.0, 0.56, 1.2],
    spawn_yaw: core::f32::consts::PI,
    fall_y: -9.0,
    goal: [0.4, 12.25, -19.4],
    medals: MedalTargets {
        gold_secs: 38.0,
        silver_secs: 55.0,
        bronze_secs: 80.0,
    },
    lighting: LevelLighting {
        sky_top: rgb(5, 12, 34),
        sky_mid: rgb(12, 30, 74),
        sky_bottom: rgb(24, 58, 118),
        fog_color: rgb(20, 48, 102),
        fog_near: 14.0,
        fog_far: 48.0,
        ambient: [0.44, 0.48, 0.58],
        key_dir: [-0.48, 0.84, 0.44],
        key_col: rgb(255, 248, 232),
        key_int: 0.72,
        rim_dir: [0.76, 0.24, -0.60],
        rim_col: rgb(120, 210, 255),
        rim_int: 0.42,
    },
    platforms: PLATFORMS,
    crystals: CRYSTALS,
    monoliths: MONOLITHS,
};
