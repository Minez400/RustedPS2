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

/// Scaffolds a new compilable PlayStation 2 Rust project at `target_dir`.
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
    fs::create_dir_all(target_dir.join("scenes")).map_err(|e| e.to_string())?;
    fs::create_dir_all(target_dir.join(".vscode")).map_err(|e| e.to_string())?;

    let sdk_slash = sdk_root.to_string_lossy().replace('\\', "/");
    let target_spec = format!("{sdk_slash}/toolchains/targets/mipsel-sony-ps2-llvm.json");

    let vscode_settings = format!(
        r#"{{
  "rust-analyzer.cargo.target": "{target_spec}",
  "rust-analyzer.cargo.extraArgs": ["-Z", "build-std=core"],
  "rust-analyzer.check.command": "check",
  "rust-analyzer.check.extraArgs": ["--target", "{target_spec}", "-Z", "build-std=core"]
}}
"#
    );

    let cargo_toml = format!(
        r#"[package]
name = "{crate_name}"
version = "0.1.0"
edition = "2021"

[dependencies]
ps2 = {{ path = "{sdk_slash}/crates/runtime/ps2" }}

[profile.release]
opt-level = 3
lto = true
codegen-units = 1
panic = "abort"

[profile.dev]
opt-level = 2
panic = "abort"
"#
    );

    let build_rs = format!(
        r#"fn main() {{
    let ld_script = "{sdk_slash}/toolchains/linkscripts/ps2_ee.ld";
    println!("cargo:rerun-if-changed={{ld_script}}");
    println!("cargo:rustc-link-arg=-T{{ld_script}}");

    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR");
    let cooked_rpak = std::path::Path::new("target/cooked/data.rpak");
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=target/cooked/data.rpak");
    if cooked_rpak.is_file() {{
        let abs = std::fs::canonicalize(cooked_rpak).expect("canonical data.rpak");
        let clean = abs.to_string_lossy();
        let clean = clean.strip_prefix(r"\\?\").unwrap_or(&clean).replace('\\', "/");
        let rs = format!("pub static RPAK_BYTES: &[u8] = include_bytes!(\"{{clean}}\");\n");
        let _ = std::fs::write(std::path::Path::new(&out_dir).join("rustedps2_rpak.rs"), rs);
    }}

    println!("cargo:rerun-if-changed=scenes");
    let main_scene = std::path::Path::new("scenes/Scene_Main.ps2scene");
    let scene_rs = if main_scene.is_file() {{
        let abs = std::fs::canonicalize(main_scene).expect("canonical Scene_Main.ps2scene");
        let clean = abs.to_string_lossy();
        let clean = clean.strip_prefix(r"\\?\").unwrap_or(&clean).replace('\\', "/");
        format!("pub static SCENE_MAIN_BYTES: Option<&[u8]> = Some(include_bytes!(\"{{clean}}\"));\n")
    }} else {{
        "pub static SCENE_MAIN_BYTES: Option<&[u8]> = None;\n".to_string()
    }};
    let _ = std::fs::write(std::path::Path::new(&out_dir).join("rustedps2_scenes.rs"), scene_rs);
}}
"#
    );

    let (default_res, fb16) = match template {
        ProjectTemplate::Game2d => ("320x224", true),
        _ => ("640x448", false),
    };
    let rps2_toml = format!(
        r#"[project]
name = "{crate_name}"
template = "{}"
video_mode = "ntsc"
title_id = "SLUS_999.00"
initial_scene = "Scene_Main"
resolution = "{default_res}"
fb_16bit = {fb16}
flicker_filter = true
ee_ram_profile = "32mb"
"#,
        template.as_str()
    );

    fs::write(target_dir.join(".vscode/settings.json"), vscode_settings)
        .map_err(|e| e.to_string())?;
    fs::write(target_dir.join("Cargo.toml"), cargo_toml).map_err(|e| e.to_string())?;
    fs::write(target_dir.join("build.rs"), build_rs).map_err(|e| e.to_string())?;
    fs::write(target_dir.join("rps2.toml"), rps2_toml).map_err(|e| e.to_string())?;
    fs::write(target_dir.join("src/main.rs"), main_rs_for(template)).map_err(|e| e.to_string())?;

    Ok(target_dir.join("Cargo.toml"))
}

fn sanitize_crate_name(raw: &str) -> String {
    let mut out: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() || out.as_bytes()[0].is_ascii_digit() {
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

#[ps2::main]
fn main() {
    let cube = spawn_cube([0.0, 0.0, 0.0], 1.15);
    set_camera([0.0, 2.0, 5.8], [0.0, 0.0, 0.0]);

    while next_frame() {
        let dt = dt();
        rotate(cube, 0.4 * dt, 0.9 * dt, 0.0);

        if pad(0).just_pressed(Btn::Select) {
            set_resolution(Res::Ntsc320x224);
        } else if pad(0).just_pressed(Btn::Start) {
            set_resolution(Res::Ntsc640x448);
        }

        draw_scene();
        show_debug();
        text!(20, 412, CYAN, "{} | {:.1} FPS | RAM: {} KB | VRAM: {} KB",
            resolution_name(), fps(), free_ram_kb(), free_vram_kb());
    }
}
"#;

const TEMPLATE_GAME_2D: &str = r#"#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main]
fn main() {
    set_resolution(Res::Ntsc320x224); // Pixel-art NI + ~3.6 MB VRAM livre!
    set_clear_color(rgb(14, 18, 34));

    let logo = load_image("logo.png");
    let font = load_font("ui.ttf");
    let mut x = 80.0f32;
    let mut vx = 90.0f32;

    while next_frame() {
        let dt = dt();
        x += (vx + pad(0).stick_x() * 140.0) * dt;
        if x < 16.0 || x > 240.0 {
            vx = -vx;
        }

        draw_image(logo, x, 92.0);
        text!(font, 16, 16, WHITE, "RustedPS2 2D | FPS: {:.1}", fps());
        show_debug();
    }
}
"#;

const TEMPLATE_HOMEBREW_APP: &str = r#"#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main]
fn main() {
    set_clear_color(rgb(10, 14, 24));
    let mut hires = true;

    while next_frame() {
        if pad(0).just_pressed(Btn::Cross) {
            hires = !hires;
            set_resolution(if hires { Res::Ntsc640x448 } else { Res::Ntsc320x224 });
        }

        let m = memory_stats();
        show_debug();
        text!(24, 96, WHITE, "PlayStation 2 Hardware Monitor");
        text!(24, 116, CYAN, "Resolucao: {} | {:.1} FPS ({:.2} ms)", resolution_name(), fps(), frame_time_ms());
        text!(24, 134, GREEN, "EE RAM Livre: {} KB (Static {} KB)", m.ee_free_kb(), m.ee_static_bytes / 1024);
        text!(24, 152, YELLOW, "GS VRAM Livre: {} KB / 4096 KB", m.vram_free_kb());
        text!(24, 170, GRAY, "SPU2 Livre: {} KB | Pressione X para mudar resolucao", m.spu2_free_kb());
    }
}
"#;
