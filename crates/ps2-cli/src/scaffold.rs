//! Project template scaffolder for `rps2 new <dir> [--template game-3d|game-2d|homebrew-app]`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::builder::{find_workspace_root, normalize_host_path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectTemplate {
    Game3d,
    Game2d,
    HomebrewApp,
}

impl ProjectTemplate {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.to_ascii_lowercase().as_str() {
            "game-3d" | "3d" => Ok(Self::Game3d),
            "game-2d" | "2d" => Ok(Self::Game2d),
            "homebrew-app" | "app" | "homebrew" => Ok(Self::HomebrewApp),
            other => Err(format!(
                "unknown template '{other}' (expected: game-3d, game-2d, homebrew-app)"
            )),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Game3d => "game-3d",
            Self::Game2d => "game-2d",
            Self::HomebrewApp => "homebrew-app",
        }
    }
}

/// Scaffolds a minimal, zero-boilerplate PlayStation 2 Rust project at `target_dir`
/// (`Cargo.toml` + `src/main.rs` + `assets/` — no `build.rs`, no `rps2.toml`, no `.ps2scene`).
pub fn scaffold_project(
    target_dir: &Path,
    template: ProjectTemplate,
    sdk_root_override: Option<&Path>,
) -> Result<PathBuf, String> {
    if target_dir.exists() && target_dir.read_dir().map(|mut d| d.next().is_some()).unwrap_or(false) {
        return Err(format!(
            "target directory '{}' already exists and is not empty",
            target_dir.display()
        ));
    }

    let sdk_root = match sdk_root_override {
        Some(p) => normalize_host_path(p.to_path_buf()),
        None => find_workspace_root()?,
    };
    let crate_name = sanitize_crate_name(
        target_dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("ps2_project"),
    );

    fs::create_dir_all(target_dir.join("src")).map_err(|e| e.to_string())?;
    fs::create_dir_all(target_dir.join("assets")).map_err(|e| e.to_string())?;
    fs::create_dir_all(target_dir.join(".vscode")).map_err(|e| e.to_string())?;

    let sdk_slash = sdk_root.to_string_lossy().replace('\\', "/");
    let target_spec = format!("{sdk_slash}/toolchains/targets/mipsel-sony-ps2-llvm.json");

    let vscode_settings = format!(
        r#"{{
  "rust-analyzer.cargo.target": "{target_spec}",
  "rust-analyzer.cargo.extraArgs": ["-Z", "build-std=core", "-Z", "build-std-features=compiler-builtins-mem", "-Z", "json-target-spec"],
  "rust-analyzer.check.command": "check",
  "rust-analyzer.check.extraArgs": ["--target", "{target_spec}", "-Z", "build-std=core", "-Z", "build-std-features=compiler-builtins-mem", "-Z", "json-target-spec"]
}}
"#
    );

    let cargo_toml = format!(
        r#"[package]
name = "{crate_name}"
version = "0.1.0"
edition = "2021"

[package.metadata.ps2]
title_id = "SLUS_999.00"

[workspace]

[dependencies]
ps2 = {{ path = "{sdk_slash}/crates/ps2" }}

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
panic = "abort"

[profile.dev]
opt-level = 2
panic = "abort"
"#
    );

    fs::write(target_dir.join(".vscode/settings.json"), vscode_settings)
        .map_err(|e| e.to_string())?;
    fs::write(target_dir.join("Cargo.toml"), cargo_toml).map_err(|e| e.to_string())?;
    fs::write(target_dir.join("src/main.rs"), main_rs_for(template)).map_err(|e| e.to_string())?;
    fs::write(target_dir.join("rustedps2.ini"), DEFAULT_BOOT_INI).map_err(|e| e.to_string())?;

    Ok(target_dir.join("Cargo.toml"))
}

const DEFAULT_BOOT_INI: &str = r#"; RustedPS2 - Configuracao de Inicializacao
[boot]
; true/1/on mostra a logo na inicializacao; false/0/off pula direto para o programa
show_logo=true
logo_duration=2.4
"#;

fn sanitize_crate_name(raw: &str) -> String {
    const RUST_KEYWORDS: &[&str] = &[
        "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn",
        "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
        "return", "self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use",
        "where", "while", "async", "await", "dyn", "abstract", "become", "box", "do", "final",
        "macro", "override", "priv", "try", "typeof", "unsized", "virtual", "yield", "test",
    ];
    let filtered: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let mut out = filtered.trim_start_matches('-').to_string();
    if out.is_empty() {
        return "ps2_game".to_string();
    }
    let first = out.as_bytes()[0];
    if first.is_ascii_digit()
        || !first.is_ascii_alphabetic()
        || RUST_KEYWORDS.contains(&out.as_str())
    {
        out.insert_str(0, "ps2_");
    }
    out
}

fn main_rs_for(template: ProjectTemplate) -> &'static str {
    match template {
        ProjectTemplate::Game3d => TEMPLATE_GAME_3D,
        ProjectTemplate::Game2d => TEMPLATE_GAME_2D,
        ProjectTemplate::HomebrewApp => TEMPLATE_HOMEBREW_APP,
    }
}

const TEMPLATE_GAME_3D: &str = r#"#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(resolution = "640x448p", depth = 16, clear_color = 0x0A1228, debug_toggle = "select")]
fn main() {
    let cube = Entity::cube([0.0, 0.25, 0.0], 1.2)
        .tint(rgb(220, 235, 255))
        .spawn();
    let mut yaw = 0.45f32;
    let mut pitch = 0.28f32;

    while next_frame() {
        let dt = dt();
        let mv = pad(0).move_axis();
        yaw -= mv[0] * 1.4 * dt;
        pitch = (pitch - mv[1] * 1.1 * dt).clamp(-1.2, 1.2);
        cube.update(|e| {
            e.rotate(0.0, 0.7 * dt, 0.0);
        });
        set_camera_orbit([0.0, 0.0, 0.0], yaw, pitch, 5.5);

        draw_scene();
        let (_, sh) = screen_size();
        text!(
            16,
            sh.saturating_sub(24),
            CYAN,
            "{} | {:.1} FPS | Ent: {} | RAM: {} KB | VRAM: {} KB",
            resolution_name(),
            fps(),
            entity_count(),
            free_ram_kb(),
            free_vram_kb()
        );
    }
}
"#;

const TEMPLATE_GAME_2D: &str = r#"#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(resolution = "320x224", depth = 16, clear_color = 0x081020, debug_toggle = "select")]
fn main() {
    let mut x = 80.0f32;
    let mut vx = 90.0f32;

    while next_frame() {
        let dt = dt();
        let (sw, _) = screen_size();
        let max_x = (sw as f32 - 48.0).max(32.0);
        x += (vx + pad(0).stick_x() * 140.0) * dt;
        if x < 16.0 || x > max_x {
            vx = -vx;
            x = x.clamp(16.0, max_x);
        }

        Draw::batch(|d| {
            d.rect(x, 92.0, 32.0, 32.0, CYAN);
        });
        text!(16, 16, WHITE, "RustedPS2 2D | {} | {:.1} FPS", resolution_name(), fps());
    }
}
"#;

const TEMPLATE_HOMEBREW_APP: &str = r#"#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(resolution = "640x448", depth = 32, debug_toggle = "select")]
fn main() {
    while next_frame() {
        if pad(0).just_pressed(Btn::Cross) {
            let next = if resolution() == Res::Ntsc640x448 {
                Res::Ntsc640x448Progressive
            } else {
                Res::Ntsc640x448
            };
            set_resolution(next);
        }

        let m = memory_stats();
        text!(24, 96, WHITE, "PlayStation 2 Hardware Monitor");
        text!(24, 116, CYAN, "Resolucao: {} | {:.1} FPS ({:.2} ms)", resolution_name(), fps(), frame_time_ms());
        text!(24, 134, GREEN, "EE RAM Livre: {} KB (Static {} KB)", m.ee_free_kb(), m.ee_static_bytes / 1024);
        text!(24, 152, YELLOW, "GS VRAM Livre: {} KB / 4096 KB", m.vram_free_kb());
        text!(24, 170, GRAY, "SPU2 Livre: {} KB | [X] Resolucao | [SEL] Debug", m.spu2_free_kb());
    }
}
"#;
