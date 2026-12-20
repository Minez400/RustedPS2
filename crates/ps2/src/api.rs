//! Ultra-ergonomic free-function API exposed via `ps2::prelude::*`.

use ps2_engine::app::{EngineError, ResolutionReport};
use ps2_engine::telemetry::MemoryStats;
use ps2_formats::Rgba32;
use ps2_hal::gs_priv::Resolution;
use ps2_hal::timer::FpsSnapshot;

pub use crate::api_layers::*;
pub use crate::api_media::*;
pub use crate::api_pad::*;
pub use crate::api_world::*;
use crate::rt;

// --- Color constants & helpers (GS RGBAQ native 0..=0x80 alpha) ---

pub const BLACK: Rgba32 = Rgba32::BLACK;
pub const WHITE: Rgba32 = Rgba32::WHITE;
pub const RED: Rgba32 = Rgba32::new(255, 64, 64, 0x80);
pub const GREEN: Rgba32 = Rgba32::new(64, 240, 128, 0x80);
pub const BLUE: Rgba32 = Rgba32::new(72, 148, 255, 0x80);
pub const CYAN: Rgba32 = Rgba32::new(96, 232, 255, 0x80);
pub const YELLOW: Rgba32 = Rgba32::new(255, 224, 72, 0x80);
pub const ORANGE: Rgba32 = Rgba32::new(255, 152, 56, 0x80);
pub const MAGENTA: Rgba32 = Rgba32::new(255, 110, 210, 0x80);
pub const GRAY: Rgba32 = Rgba32::new(150, 160, 175, 0x80);
pub const TRANSPARENT: Rgba32 = Rgba32::new(0, 0, 0, 0);

#[inline]
pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba32 {
    Rgba32::new(r, g, b, 0x80)
}

/// Builds an [`Rgba32`] using **native GS alpha (`0..=128`, where `0x80` = opaque)**.
///
/// For standard 8-bit `0..=255` alpha (CSS/PNG/sRGB convention), use [`rgba8`].
#[inline]
pub const fn rgba(r: u8, g: u8, b: u8, a_gs_0_to_128: u8) -> Rgba32 {
    let a = if a_gs_0_to_128 > 0x80 {
        0x80
    } else {
        a_gs_0_to_128
    };
    Rgba32::new(r, g, b, a)
}

/// Builds an [`Rgba32`] from standard 8-bit RGBA (`0..=255` for all channels), converting
/// alpha cleanly into PS2 GS `0..=128` scale (`255` -> `0x80` opaque, `128` -> `0x40` 50%).
#[inline]
pub const fn rgba8(r: u8, g: u8, b: u8, a_0_to_255: u8) -> Rgba32 {
    ps2_engine::draw2d::Color::from_rgba8(r, g, b, a_0_to_255)
}

/// Converts standard sRGB `0..=255` RGB into neutral GS texture/font modulation (`0..=128`).
#[inline]
pub const fn tint_rgb(r: u8, g: u8, b: u8) -> Rgba32 {
    ps2_engine::draw2d::Color::tint_rgb(r, g, b)
}

/// Converts `0xRRGGBB` sRGB hex into GS texture/font modulation (`0xFFFFFF` -> `128,128,128`).
#[inline]
pub const fn tint_hex(rgb: u32) -> Rgba32 {
    ps2_engine::draw2d::Color::tint_hex(rgb)
}

/// Linearly interpolates between two GS RGBA colors (`t` clamped to `0.0..=1.0`).
#[inline]
pub fn lerp_color(a: Rgba32, b: Rgba32, t: f32) -> Rgba32 {
    let c = ps2_engine::draw2d::Color::lerp(a, b, t);
    rgba(c.r, c.g, c.b, c.a)
}

/// Short alias for [`Resolution`] (`Res::Ntsc320x224`, `Res::Ntsc640x448`, `Res::Pal640x512`, etc.).
pub type Res = Resolution;

// --- Frame timing & FPS ---

#[inline]
pub fn next_frame() -> bool {
    rt::advance_frame()
}

#[inline]
pub fn dt() -> f32 {
    rt::with_app(|app| app.delta_secs())
}

#[inline]
pub fn elapsed_secs() -> f32 {
    fps_snapshot().total_secs
}

#[inline]
pub fn fps() -> f32 {
    rt::with_app(|app| app.fps().fps)
}

#[inline]
pub fn frame_time_ms() -> f32 {
    rt::with_app(|app| app.fps().frame_time_ms)
}

#[inline]
pub fn cpu_usage() -> f32 {
    rt::with_app(|app| app.fps().ee_cpu_percent)
}

#[inline]
pub fn fps_snapshot() -> FpsSnapshot {
    rt::with_app(|app| app.fps())
}

// --- Free RAM / VRAM / SPU2 telemetry ---

#[inline]
pub fn memory_stats() -> MemoryStats {
    rt::with_app(|app| app.memory_stats())
}

#[inline]
pub fn free_ram_bytes() -> usize {
    memory_stats().ee_free_bytes
}

#[inline]
pub fn free_ram_kb() -> usize {
    memory_stats().ee_free_kb()
}

#[inline]
pub fn free_ram_mb() -> f32 {
    memory_stats().ee_free_mb()
}

#[inline]
pub fn total_ram_bytes() -> usize {
    memory_stats().ee_total_bytes
}

#[inline]
pub fn total_ram_kb() -> usize {
    memory_stats().ee_total_kb()
}

#[inline]
pub fn total_ram_mb() -> f32 {
    memory_stats().ee_total_mb()
}

#[inline]
pub fn free_vram_bytes() -> u32 {
    rt::with_app(|app| app.vram_mut().usage().free_bytes)
}

#[inline]
pub fn free_vram_kb() -> u32 {
    free_vram_bytes() / 1024
}

#[inline]
pub fn free_spu2_kb() -> u32 {
    rt::with_app(|app| app.spu2_mut().free_ram_bytes() / 1024)
}

// --- Display & resolution switching ---

#[inline]
pub fn set_resolution(res: Resolution) -> bool {
    rt::with_app(|app| app.set_resolution(res).is_ok())
}

#[inline]
pub fn try_set_resolution(res: Resolution) -> Result<ResolutionReport, EngineError> {
    rt::with_app(|app| app.set_resolution(res))
}

#[inline]
pub fn set_16bit_color(enabled: bool) -> bool {
    rt::with_app(|app| app.set_16bit_color(enabled).is_ok())
}

#[inline]
pub fn set_flicker_filter(enabled: bool) -> bool {
    rt::with_app(|app| app.set_flicker_filter(enabled).is_ok())
}

#[inline]
pub fn compact_vram() -> bool {
    rt::with_app(|app| app.compact_vram().is_ok())
}

#[inline]
pub fn try_compact_vram() -> Result<ResolutionReport, EngineError> {
    rt::with_app(|app| app.compact_vram())
}

#[inline]
pub fn resolution() -> Resolution {
    rt::with_app(|app| app.resolution())
}

#[inline]
pub fn resolution_name() -> &'static str {
    resolution().label()
}

#[inline]
pub fn screen_size() -> (u16, u16) {
    resolution().dimensions()
}

/// Returns the active display dimensions as `(width, height)` in `f32` pixels (zero casts).
#[inline]
pub fn screen_size_f32() -> (f32, f32) {
    let (w, h) = screen_size();
    (f32::from(w), f32::from(h))
}

/// Returns the full active screen bounds as a [`ps2_engine::ui::Rect`].
#[inline]
pub fn screen_rect() -> ps2_engine::ui::Rect {
    let (w, h) = screen_size_f32();
    ps2_engine::ui::Rect::new(0.0, 0.0, w, h)
}

/// Returns the active screen midpoint `[cx, cy]` in `f32` pixels.
#[inline]
pub fn screen_center() -> [f32; 2] {
    let (w, h) = screen_size_f32();
    [w * 0.5, h * 0.5]
}
