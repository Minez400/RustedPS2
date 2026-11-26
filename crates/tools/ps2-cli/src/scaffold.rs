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

    let sdk_slash = sdk_root.to_string_lossy().replace('\\', "/");

    let cargo_toml = format!(
        r#"[package]
name = "{crate_name}"
version = "0.1.0"
edition = "2021"

[dependencies]
ps2-formats = {{ path = "{sdk_slash}/crates/shared/ps2-formats" }}
ps2-hal = {{ path = "{sdk_slash}/crates/runtime/ps2-hal" }}
ps2-dma = {{ path = "{sdk_slash}/crates/runtime/ps2-dma" }}
ps2-vu = {{ path = "{sdk_slash}/crates/runtime/ps2-vu" }}
ps2-gs = {{ path = "{sdk_slash}/crates/runtime/ps2-gs" }}
ps2-io = {{ path = "{sdk_slash}/crates/runtime/ps2-io" }}
ps2-engine = {{ path = "{sdk_slash}/crates/runtime/ps2-engine" }}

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
}}
"#
    );

    let rps2_toml = format!(
        r#"[project]
name = "{crate_name}"
template = "{}"
video_mode = "ntsc"
title_id = "SLUS_999.00"
"#,
        template.as_str()
    );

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
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

use core::panic::PanicInfo;

use ps2_engine::camera::Camera;
use ps2_engine::ecs::World;
use ps2_engine::ui::{Rect, UiContext};
use ps2_formats::{PixelStorageMode, Rgba32};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_frame, encode_scissor, encode_xyoffset, encode_zbuf, GsReg,
};
use ps2_vu::math::Vec4;

const SCREEN_W: f32 = 640.0;
const SCREEN_H: f32 = 448.0;

#[unsafe(no_mangle)]
pub extern "C" fn ps2_main() -> ! {
    let mut world = World::<32>::new();
    let _cam = Camera::new(Vec4::point(0.0, 2.0, 6.0), Vec4::point(0.0, 0.0, 0.0), SCREEN_W / SCREEN_H);
    let _ = world.spawn(Vec4::point(0.0, 0.0, 0.0), [0.0; 3], 1.0, 1.0, None);
    let ui = UiContext::new(SCREEN_W, SCREEN_H);

    #[cfg(target_arch = "mips")]
    {
        ps2_hal::gs_priv::hw::init_ntsc_640x448();
        ps2_hal::dmac::hw::enable_dmac();
        let mut pkt = GifPacket::<64>::new();
        loop {
            pkt.clear();
            let _ = pkt.push_ad(GsReg::Frame1, encode_frame(0, 10, PixelStorageMode::Psmct32, 0));
            let _ = pkt.push_ad(GsReg::Zbuf1, encode_zbuf(140, PixelStorageMode::Psmz24, false));
            let _ = pkt.push_ad(
                GsReg::Xyoffset1,
                encode_xyoffset(coord_to_gs_fixed4(ui.origin_x, 0.0), coord_to_gs_fixed4(ui.origin_y, 0.0)),
            );
            let _ = pkt.push_ad(GsReg::Scissor1, encode_scissor(0, 639, 0, 447));
            let _ = pkt.push_ad(GsReg::Prmodecont, 1);
            ui.begin_overlay(&mut pkt);
            ui.draw_rect(&mut pkt, Rect::new(0.0, 0.0, SCREEN_W, SCREEN_H), world.clear_color);
            ui.draw_panel(
                &mut pkt,
                Rect::new(24.0, 24.0, 280.0, 64.0),
                Rgba32::new(16, 28, 52, 0x80),
                Rgba32::new(80, 180, 255, 0x80),
            );
            ps2_hal::dmac::hw::send_gif_normal(pkt.finish_eop());
            ps2_hal::gs_priv::hw::wait_vsync();
        }
    }

    #[cfg(not(target_arch = "mips"))]
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    loop {
        #[cfg(target_arch = "mips")]
        unsafe {
            core::arch::asm!("nop", "nop", "nop", "nop", "nop", "nop", options(nomem, nostack));
        }
        #[cfg(not(target_arch = "mips"))]
        core::hint::spin_loop();
    }
}
"#;

const TEMPLATE_GAME_2D: &str = r#"#![no_std]
#![no_main]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

use core::panic::PanicInfo;

use ps2_engine::ui::{Rect, UiContext};
use ps2_formats::{PixelStorageMode, Rgba32};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_frame, encode_scissor, encode_xyoffset, GsReg,
};

#[unsafe(no_mangle)]
pub extern "C" fn ps2_main() -> ! {
    let ui = UiContext::new(640.0, 448.0);
    #[cfg(target_arch = "mips")]
    {
        ps2_hal::gs_priv::hw::init_ntsc_640x448();
        ps2_hal::dmac::hw::enable_dmac();
        let mut pkt = GifPacket::<64>::new();
        let mut bx = 64.0f32;
        let mut vx = 4.0f32;
        loop {
            pkt.clear();
            let _ = pkt.push_ad(GsReg::Frame1, encode_frame(0, 10, PixelStorageMode::Psmct32, 0));
            let _ = pkt.push_ad(
                GsReg::Xyoffset1,
                encode_xyoffset(coord_to_gs_fixed4(ui.origin_x, 0.0), coord_to_gs_fixed4(ui.origin_y, 0.0)),
            );
            let _ = pkt.push_ad(GsReg::Scissor1, encode_scissor(0, 639, 0, 447));
            let _ = pkt.push_ad(GsReg::Prmodecont, 1);
            ui.begin_overlay(&mut pkt);
            ui.draw_rect(&mut pkt, Rect::new(0.0, 0.0, 640.0, 448.0), Rgba32::new(14, 18, 34, 0x80));
            ui.draw_rect(&mut pkt, Rect::new(bx, 192.0, 64.0, 64.0), Rgba32::new(80, 230, 140, 0x80));
            ps2_hal::dmac::hw::send_gif_normal(pkt.finish_eop());
            ps2_hal::gs_priv::hw::wait_vsync();
            bx += vx;
            if bx < 24.0 || bx > 552.0 {
                vx = -vx;
            }
        }
    }
    #[cfg(not(target_arch = "mips"))]
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    loop {
        #[cfg(target_arch = "mips")]
        unsafe {
            core::arch::asm!("nop", "nop", "nop", "nop", "nop", "nop", options(nomem, nostack));
        }
        #[cfg(not(target_arch = "mips"))]
        core::hint::spin_loop();
    }
}
"#;

const TEMPLATE_HOMEBREW_APP: &str = r#"#![no_std]
#![no_main]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

use core::panic::PanicInfo;

use ps2_engine::ui::{MenuState, Rect, UiContext};
use ps2_formats::{PixelStorageMode, Rgba32};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_frame, encode_scissor, encode_xyoffset, GsReg,
};

#[unsafe(no_mangle)]
pub extern "C" fn ps2_main() -> ! {
    let ui = UiContext::new(640.0, 448.0);
    let _menu = MenuState::new(3);
    #[cfg(target_arch = "mips")]
    {
        ps2_hal::gs_priv::hw::init_ntsc_640x448();
        ps2_hal::dmac::hw::enable_dmac();
        let mut pkt = GifPacket::<64>::new();
        loop {
            pkt.clear();
            let _ = pkt.push_ad(GsReg::Frame1, encode_frame(0, 10, PixelStorageMode::Psmct32, 0));
            let _ = pkt.push_ad(
                GsReg::Xyoffset1,
                encode_xyoffset(coord_to_gs_fixed4(ui.origin_x, 0.0), coord_to_gs_fixed4(ui.origin_y, 0.0)),
            );
            let _ = pkt.push_ad(GsReg::Scissor1, encode_scissor(0, 639, 0, 447));
            let _ = pkt.push_ad(GsReg::Prmodecont, 1);
            ui.begin_overlay(&mut pkt);
            ui.draw_rect(&mut pkt, Rect::new(0.0, 0.0, 640.0, 448.0), Rgba32::new(10, 14, 24, 0x80));
            ui.draw_panel(
                &mut pkt,
                Rect::new(40.0, 32.0, 560.0, 384.0),
                Rgba32::new(18, 26, 44, 0x80),
                Rgba32::new(96, 176, 255, 0x80),
            );
            ps2_hal::dmac::hw::send_gif_normal(pkt.finish_eop());
            ps2_hal::gs_priv::hw::wait_vsync();
        }
    }
    #[cfg(not(target_arch = "mips"))]
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    loop {
        #[cfg(target_arch = "mips")]
        unsafe {
            core::arch::asm!("nop", "nop", "nop", "nop", "nop", "nop", options(nomem, nostack));
        }
        #[cfg(not(target_arch = "mips"))]
        core::hint::spin_loop();
    }
}
"#;
