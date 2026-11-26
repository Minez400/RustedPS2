//! Scene control, 2D sprites, custom fonts, 3D models, and SPU2 audio API for `ps2::prelude::*`.

use ps2_engine::audio::{AudioError, SoundHandle};
use ps2_engine::custom_font::{FontError, FontHandle};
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
pub fn show_debug() {
    rt::with_app(|app| app.debug_overlay());
}

/// Loads a cooked PNG/image by relative path under `assets/` (falls back cleanly if missing).
#[inline]
pub fn load_image(path: &str) -> TextureHandle {
    try_load_image(path).unwrap_or(TextureHandle(u16::MAX))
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
    rt::with_app(|app| {
        let _ = app.play_sound(sound, 1.0, 0.0);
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

#[inline]
pub fn measure_text(font: FontHandle, scale: f32, msg: &str) -> (f32, f32) {
    rt::with_app(|app| app.measure_text(font, scale, msg))
}

#[inline]
pub fn draw_rect(x: f32, y: f32, w: f32, h: f32, color: Rgba32) {
    rt::with_app(|app| app.draw_rect_2d(x, y, w, h, color));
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
