//! Fase 2: Pontes do Vazio (Ciano / Esmeralda / Âmbar).

use ps2::prelude::{rgb, Rgba32};

use super::{LevelDef, LevelLighting, MedalTargets, MonolithSpec, PlatformSpec};

const C_BASE: Rgba32 = rgb(78, 196, 212);
const C_HUB: Rgba32 = rgb(92, 224, 228);
const C_MOVE: Rgba32 = rgb(192, 252, 250);
const C_CRUMBLE: Rgba32 = rgb(255, 226, 202);
const C_BOUNCE: Rgba32 = rgb(224, 255, 232);
const C_HIGH: Rgba32 = rgb(104, 232, 192);
const C_GOAL: Rgba32 = rgb(255, 244, 204);

const PLATFORMS: &[PlatformSpec] = &[
    PlatformSpec::solid(-1.3, 0.0, 0.0, 1.35, C_BASE),
    PlatformSpec::solid(1.3, 0.0, 0.0, 1.35, C_BASE),
    PlatformSpec::crumble(0.0, 0.2, -3.6, 0.95, C_CRUMBLE),
    PlatformSpec::crumble(0.0, 0.4, -6.5, 0.95, C_CRUMBLE),
    PlatformSpec::crumble(0.0, 0.6, -9.4, 0.95, C_CRUMBLE),
    // Checkpoint 1 (bifurcação: Esquerda = Móveis | Direita = Magma Veloz)
    PlatformSpec::checkpoint(-1.2, 0.8, -12.6, 1.25, C_HUB),
    PlatformSpec::checkpoint(1.2, 0.8, -12.6, 1.25, C_HUB),
    PlatformSpec::moving([-2.4, 1.2, -16.2], 1.05, [1.0, 0.0, 0.0], 1.5, 1.40, 0.0, C_MOVE),
    PlatformSpec::moving([-0.4, 1.8, -19.4], 1.05, [1.0, 0.0, 0.0], 1.5, 1.40, core::f32::consts::PI, C_MOVE),
    PlatformSpec::moving([-2.0, 2.4, -22.6], 1.05, [1.0, 0.0, 0.0], 1.5, 1.40, core::f32::consts::FRAC_PI_2, C_MOVE),
    PlatformSpec::crumble(4.6, 1.2, -15.4, 0.9, C_CRUMBLE),
    PlatformSpec::crumble(5.6, 1.8, -18.4, 0.9, C_CRUMBLE),
    PlatformSpec::crumble(4.6, 2.4, -21.4, 0.9, C_CRUMBLE),
    // Checkpoint 2 + Trampolim
    PlatformSpec::checkpoint(0.0, 2.8, -26.0, 1.5, C_HUB),
    PlatformSpec::solid(2.8, 2.8, -26.0, 1.5, C_HUB),
    PlatformSpec::bounce(3.2, 3.15, -26.0, 0.74, C_BOUNCE),
    // Ponte aérea até o Altar
    PlatformSpec::solid(7.4, 6.2, -26.0, 1.05, C_HIGH),
    PlatformSpec::solid(10.6, 6.4, -26.0, 1.15, C_HIGH),
    PlatformSpec::moving([10.6, 6.6, -22.0], 1.05, [0.0, 0.0, 1.0], 1.3, 1.32, 0.0, C_MOVE),
    PlatformSpec::crumble(10.6, 7.0, -17.6, 0.95, C_CRUMBLE),
    PlatformSpec::moving([10.6, 7.4, -14.2], 1.05, [1.0, 0.0, 0.0], 1.6, 1.35, 1.1, C_MOVE),
    PlatformSpec::crumble(10.6, 7.8, -10.8, 0.95, C_CRUMBLE),
    PlatformSpec::solid(10.6, 8.2, -7.8, 1.0, C_HIGH),
    PlatformSpec::goal_pad(9.2, 8.4, -4.4, 1.4, C_GOAL),
    PlatformSpec::goal_pad(12.0, 8.4, -4.4, 1.4, C_GOAL),
];

const CRYSTALS: &[[f32; 3]] = &[
    [0.0, 1.4, -6.5],
    [-2.4, 2.35, -16.2],
    [-0.4, 2.95, -19.4],
    [5.6, 2.85, -18.4],
    [4.6, 3.45, -21.4],
    [7.4, 7.35, -26.0],
    [10.6, 8.05, -17.6],
    [10.6, 9.25, -7.8],
];

const MONOLITHS: &[MonolithSpec] = &[
    MonolithSpec { pos: [-9.0, -1.0, -8.0], scale_xyz: [1.4, 11.0, 1.4], color: rgb(118, 224, 224), phase: 0.4 },
    MonolithSpec { pos: [9.5, -2.0, -10.0], scale_xyz: [1.3, 10.0, 1.3], color: rgb(110, 212, 206), phase: 1.5 },
    MonolithSpec { pos: [-9.5, 1.0, -24.0], scale_xyz: [1.7, 13.5, 1.7], color: rgb(124, 232, 226), phase: 2.7 },
    MonolithSpec { pos: [17.5, 3.0, -29.0], scale_xyz: [1.8, 14.5, 1.8], color: rgb(132, 236, 212), phase: 3.9 },
    MonolithSpec { pos: [18.5, 4.5, -14.0], scale_xyz: [1.5, 12.0, 1.5], color: rgb(140, 238, 220), phase: 4.8 },
    MonolithSpec { pos: [11.0, 4.0, 3.5], scale_xyz: [1.7, 13.0, 1.7], color: rgb(146, 235, 228), phase: 5.5 },
];

pub const LEVEL: LevelDef = LevelDef {
    name: "2. Pontes do Vazio",
    subtitle: "Blocos incandescentes e plataformas sincronizadas",
    spawn: [0.0, 0.56, 0.0],
    spawn_yaw: core::f32::consts::PI,
    fall_y: -9.0,
    goal: [10.6, 9.65, -4.4],
    medals: MedalTargets {
        gold_secs: 42.0,
        silver_secs: 60.0,
        bronze_secs: 88.0,
    },
    lighting: LevelLighting {
        sky_top: rgb(4, 20, 32),
        sky_mid: rgb(10, 46, 62),
        sky_bottom: rgb(22, 82, 96),
        fog_color: rgb(18, 68, 82),
        fog_near: 13.0,
        fog_far: 45.0,
        ambient: [0.42, 0.50, 0.54],
        key_dir: [0.45, 0.85, 0.36],
        key_col: rgb(238, 255, 246),
        key_int: 0.72,
        rim_dir: [-0.72, 0.22, -0.64],
        rim_col: rgb(255, 192, 128),
        rim_int: 0.40,
    },
    platforms: PLATFORMS,
    crystals: CRYSTALS,
    monoliths: MONOLITHS,
};
