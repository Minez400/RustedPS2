//! Scene control, 2D sprites, custom fonts, 3D models, and SPU2 audio API for `ps2::prelude::*`.

use ps2_engine::audio::{AudioError, SoundHandle};
use ps2_engine::custom_font::{FontError, FontHandle};
use ps2_engine::ecs::EntityId;
use ps2_engine::mesh_loader::{MeshError, MeshHandle};
use ps2_engine::scene::SceneId;
use ps2_engine::sprite::SpriteParams;
use ps2_engine::texture::{TextureError, TextureHandle};
use ps2_engine::ui::Rect;
use ps2_formats::Rgba32;

use crate::rt;

#[inline]
pub fn set_clear_color(color: Rgba32) {
    rt::with_app(|app| app.world.clear_color = color);
}

#[inline]
pub fn draw_scene() {
    rt::with_app(|app| app.draw_world());
}

#[inline]
pub fn load_scene(name: &str) {
    rt::with_app(|app| app.scenes.request_switch(SceneId::from_name(name)));
}

#[inline]
pub fn entity_count() -> usize {
    rt::with_app(|app| app.entity_count())
}

#[inline]
pub fn entity_at(ordinal: usize) -> Option<EntityId> {
    rt::with_app(|app| app.entity_id_at(ordinal))
}

#[inline]
pub fn show_debug() {
    rt::with_app(|app| app.debug_overlay());
}

/// Loads a cooked PNG/image by relative path under `assets/` (falls back cleanly if missing).
#[inline]
pub fn load_image(path: &str) -> TextureHandle {
    try_load_image(path).unwrap_or(TextureHandle::INVALID)
}

#[inline]
pub fn try_load_image(path: &str) -> Result<TextureHandle, TextureError> {
    rt::with_app(|app| app.load_texture(path))
}

/// Loads a cooked `.ttf`/`.otf` font by relative path under `assets/` (falls back to 5x7 font).
#[inline]
pub fn load_font(path: &str) -> FontHandle {
    try_load_font(path).unwrap_or(FontHandle::DEFAULT)
}

#[inline]
pub fn try_load_font(path: &str) -> Result<FontHandle, FontError> {
    rt::with_app(|app| app.load_font(path))
}

/// Loads an embedded/in-memory `.ps2font` byte slice and pins its GS VRAM atlas across scene reloads.
#[inline]
pub fn try_load_font_pinned(name: &str, ps2font_bytes: &[u8]) -> Result<FontHandle, FontError> {
    rt::with_app(|app| app.load_font_pinned(name, ps2font_bytes))
}

#[inline]
pub fn load_sound(path: &str) -> SoundHandle {
    try_load_sound(path).unwrap_or(SoundHandle::INVALID)
}

#[inline]
pub fn try_load_sound(path: &str) -> Result<SoundHandle, AudioError> {
    rt::with_app(|app| app.load_sound(path))
}

#[inline]
pub fn play_sound(sound: SoundHandle) {
    play_sound_ex(sound, 1.0, 0.0);
}

/// Plays a loaded SPU2 sound with explicit `volume` (`0.0..=1.0`) and stereo `pan` (`-1.0..=1.0`).
#[inline]
pub fn play_sound_ex(sound: SoundHandle, volume: f32, pan: f32) {
    rt::with_app(|app| {
        let _ = app.play_sound(sound, volume, pan);
    });
}

#[inline]
pub fn load_model(path: &str) -> MeshHandle {
    try_load_model(path).unwrap_or(MeshHandle::INVALID)
}

#[inline]
pub fn try_load_model(path: &str) -> Result<MeshHandle, MeshError> {
    rt::with_app(|app| app.load_mesh(path))
}

#[inline]
pub fn draw_model(mesh: MeshHandle, pos: [f32; 3], rot: [f32; 3], scale: f32) {
    rt::with_app(|app| app.draw_mesh(mesh, pos, rot, scale));
}

#[inline]
pub fn draw_image(tex: TextureHandle, x: f32, y: f32) {
    rt::with_app(|app| app.draw_sprite(tex, x, y));
}

#[inline]
pub fn draw_sprite_ex(tex: TextureHandle, params: SpriteParams) {
    rt::with_app(|app| app.draw_sprite_ex(tex, params));
}

#[inline]
pub fn draw_nine_slice(tex: TextureHandle, x: f32, y: f32, w: f32, h: f32, border: f32) {
    rt::with_app(|app| app.draw_nine_slice(tex, x, y, w, h, border));
}

/// Draws a camera-facing textured billboard projected from 3D world space.
#[inline]
pub fn draw_billboard_3d(tex: TextureHandle, pos: [f32; 3], size: [f32; 2], tint: Rgba32) {
    rt::with_app(|app| app.draw_billboard_3d(tex, pos, size, tint));
}

/// Selects GS texture filtering (`TexFilter::Nearest` or `TexFilter::Linear`) for built-in bitmap text.
#[inline]
pub fn set_text_filter(filter: ps2_gs::tex_regs::TexFilter) {
    let bilinear = matches!(filter, ps2_gs::tex_regs::TexFilter::Linear);
    rt::with_app(|app| app.set_text_bilinear(bilinear));
}

#[inline]
pub fn measure_text(font: FontHandle, scale: f32, msg: &str) -> (f32, f32) {
    rt::with_app(|app| app.measure_text(font, scale, msg))
}

#[inline]
pub fn draw_rect(x: f32, y: f32, w: f32, h: f32, color: Rgba32) {
    rt::with_app(|app| app.draw_rect_2d(x, y, w, h, color));
}

#[inline]
pub fn draw_rect_outline(x: f32, y: f32, w: f32, h: f32, thickness: f32, color: Rgba32) {
    rt::with_app(|app| app.draw_rect_outline_2d(Rect::new(x, y, w, h), thickness, color));
}

#[inline]
pub fn draw_gradient_rect(x: f32, y: f32, w: f32, h: f32, top: Rgba32, bottom: Rgba32) {
    rt::with_app(|app| app.draw_gradient_rect_2d(Rect::new(x, y, w, h), top, bottom));
}

#[inline]
pub fn draw_line(x0: f32, y0: f32, x1: f32, y1: f32, color: Rgba32) {
    rt::with_app(|app| app.draw_line_2d(x0, y0, x1, y1, color));
}

#[inline]
pub fn draw_panel(x: f32, y: f32, w: f32, h: f32, bg: Rgba32, border: Rgba32) {
    rt::with_app(|app| app.draw_panel_2d(x, y, w, h, bg, border));
}

#[inline]
pub fn draw_progress_bar(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    ratio: f32,
    bg: Rgba32,
    fill: Rgba32,
) {
    rt::with_app(|app| app.draw_progress_bar_2d(Rect::new(x, y, w, h), ratio, bg, fill));
}

#[inline]
pub fn try_create_rgba_texture(
    name: &str,
    width: u16,
    height: u16,
) -> Result<TextureHandle, TextureError> {
    rt::with_app(|app| app.create_dynamic_rgba_texture(name, width, height))
}

#[inline]
pub fn try_create_and_upload_rgba_texture(
    name: &str,
    width: u16,
    height: u16,
    rgba_pixels: &[u8],
) -> Result<TextureHandle, TextureError> {
    rt::with_app(|app| app.create_and_upload_dynamic_rgba_texture(name, width, height, rgba_pixels))
}

#[inline]
pub fn try_update_rgba_texture(
    tex: TextureHandle,
    rgba_pixels: &[u8],
) -> Result<(), TextureError> {
    rt::with_app(|app| app.update_dynamic_rgba_texture(tex, rgba_pixels))
}

#[inline]
pub fn try_create_rgb5551_texture(
    name: &str,
    width: u16,
    height: u16,
) -> Result<TextureHandle, TextureError> {
    rt::with_app(|app| app.create_dynamic_rgb5551_texture(name, width, height))
}

#[inline]
pub fn try_update_rgb5551_texture(
    tex: TextureHandle,
    rgb5551_pixels: &[u8],
) -> Result<(), TextureError> {
    rt::with_app(|app| app.update_dynamic_rgb5551_texture(tex, rgb5551_pixels))
}