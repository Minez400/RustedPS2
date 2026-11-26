//! Ultra-ergonomic free-function API exposed via `ps2::prelude::*`.

use ps2_engine::app::{EngineError, ResolutionReport};
use ps2_engine::audio::{AudioError, SoundHandle};
use ps2_engine::custom_font::{FontError, FontHandle};
use ps2_engine::ecs::EntityId;
use ps2_engine::mesh_loader::{MeshError, MeshHandle};
use ps2_engine::scene::SceneId;
use ps2_engine::sprite::SpriteParams;
use ps2_engine::telemetry::MemoryStats;
use ps2_engine::texture::{TextureError, TextureHandle};
use ps2_formats::Rgba32;
use ps2_hal::gs_priv::Resolution;
use ps2_hal::timer::FpsSnapshot;
use ps2_io::pad::PadButtons;

use crate::rt;

const INVALID_ENTITY: EntityId = EntityId {
    index: u16::MAX,
    generation: 0,
};

// --- Color constants & helpers (GS RGBAQ native 0..=0x80 alpha) ---

pub const BLACK: Rgba32 = Rgba32::BLACK;
pub const WHITE: Rgba32 = Rgba32::WHITE;
pub const RED: Rgba32 = Rgba32::new(255, 64, 64, 0x80);
pub const GREEN: Rgba32 = Rgba32::new(64, 240, 128, 0x80);
pub const BLUE: Rgba32 = Rgba32::new(72, 148, 255, 0x80);
pub const CYAN: Rgba32 = Rgba32::new(96, 232, 255, 0x80);
pub const YELLOW: Rgba32 = Rgba32::new(255, 224, 72, 0x80);
pub const MAGENTA: Rgba32 = Rgba32::new(255, 110, 210, 0x80);
pub const GRAY: Rgba32 = Rgba32::new(150, 160, 175, 0x80);

#[inline]
pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba32 {
    Rgba32::new(r, g, b, 0x80)
}

#[inline]
pub const fn rgba(r: u8, g: u8, b: u8, a_gs_0_to_128: u8) -> Rgba32 {
    let a = if a_gs_0_to_128 > 0x80 {
        0x80
    } else {
        a_gs_0_to_128
    };
    Rgba32::new(r, g, b, a)
}

// --- Resolution presets (`Res` alias to `Resolution`) ---

/// Short alias for [`Resolution`] (`Res::Ntsc320x224`, `Res::Ntsc640x448`, `Res::Pal640x512`, etc.).
pub type Res = Resolution;

// --- DualShock 2 button presets (`Btn::*`) ---

/// Readable DualShock 2 button enum for [`pad`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Cross,
    Circle,
    Square,
    Triangle,
    Up,
    Down,
    Left,
    Right,
    Start,
    Select,
    L1,
    R1,
    L2,
    R2,
    L3,
    R3,
}

impl Btn {
    #[inline]
    pub const fn mask(self) -> PadButtons {
        match self {
            Self::Cross => PadButtons::CROSS,
            Self::Circle => PadButtons::CIRCLE,
            Self::Square => PadButtons::SQUARE,
            Self::Triangle => PadButtons::TRIANGLE,
            Self::Up => PadButtons::UP,
            Self::Down => PadButtons::DOWN,
            Self::Left => PadButtons::LEFT,
            Self::Right => PadButtons::RIGHT,
            Self::Start => PadButtons::START,
            Self::Select => PadButtons::SELECT,
            Self::L1 => PadButtons::L1,
            Self::R1 => PadButtons::R1,
            Self::L2 => PadButtons::L2,
            Self::R2 => PadButtons::R2,
            Self::L3 => PadButtons::L3,
            Self::R3 => PadButtons::R3,
        }
    }
}

impl From<Btn> for PadButtons {
    #[inline]
    fn from(value: Btn) -> Self {
        value.mask()
    }
}

/// Snapshot handle to DualShock 2 controller port (`0` or `1`).
#[derive(Clone, Copy, Debug)]
pub struct PadHandle {
    port: usize,
}

impl PadHandle {
    #[inline]
    pub fn down(self, btn: impl Into<PadButtons>) -> bool {
        let mask = btn.into();
        rt::with_app(|app| app.pad(self.port).is_down(mask))
    }

    #[inline]
    pub fn just_pressed(self, btn: impl Into<PadButtons>) -> bool {
        let mask = btn.into();
        rt::with_app(|app| app.pad(self.port).just_pressed(mask))
    }

    #[inline]
    pub fn just_released(self, btn: impl Into<PadButtons>) -> bool {
        let mask = btn.into();
        rt::with_app(|app| app.pad(self.port).just_released(mask))
    }

    #[inline]
    pub fn stick_x(self) -> f32 {
        rt::with_app(|app| app.pad(self.port).left_stick()[0])
    }

    #[inline]
    pub fn stick_y(self) -> f32 {
        rt::with_app(|app| app.pad(self.port).left_stick()[1])
    }

    #[inline]
    pub fn left_stick(self) -> [f32; 2] {
        rt::with_app(|app| app.pad(self.port).left_stick())
    }

    #[inline]
    pub fn right_stick(self) -> [f32; 2] {
        rt::with_app(|app| app.pad(self.port).right_stick())
    }

    #[inline]
    pub fn rumble(self, small: bool, large: u8) {
        rt::with_app(|app| {
            let mut st = *app.pad(self.port);
            st.set_rumble(small, large);
            app.set_pad_state(self.port, st);
        });
    }
}

#[inline]
pub const fn pad(port: usize) -> PadHandle {
    PadHandle { port }
}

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
pub fn free_vram_bytes() -> u32 {
    memory_stats().vram_free_bytes
}

#[inline]
pub fn free_vram_kb() -> u32 {
    memory_stats().vram_free_kb()
}

#[inline]
pub fn free_spu2_kb() -> u32 {
    memory_stats().spu2_free_kb()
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

// --- 3D scene, camera & Pyrite64 debug overlay ---

#[inline]
pub fn spawn_cube(pos: [f32; 3], scale: f32) -> EntityId {
    spawn_colored_cube(pos, scale, WHITE)
}

#[inline]
pub fn spawn_colored_cube(pos: [f32; 3], scale: f32, tint: Rgba32) -> EntityId {
    rt::with_app(|app| app.spawn_cube(pos, scale, tint).unwrap_or(INVALID_ENTITY))
}

#[inline]
pub fn try_spawn_cube(pos: [f32; 3], scale: f32, tint: Rgba32) -> Option<EntityId> {
    rt::with_app(|app| app.spawn_cube(pos, scale, tint))
}

#[inline]
pub fn rotate(id: EntityId, rx: f32, ry: f32, rz: f32) {
    rt::with_app(|app| app.rotate_entity(id, rx, ry, rz));
}

#[inline]
pub fn move_by(id: EntityId, dx: f32, dy: f32, dz: f32) {
    rt::with_app(|app| app.move_entity(id, dx, dy, dz));
}

#[inline]
pub fn set_pos(id: EntityId, pos: [f32; 3]) {
    rt::with_app(|app| {
        app.world
            .set_position(id, ps2_vu::math::Vec4::point(pos[0], pos[1], pos[2]));
    });
}

#[inline]
pub fn sin(rad: f32) -> f32 {
    ps2_vu::trig::sin_f32(rad)
}

#[inline]
pub fn cos(rad: f32) -> f32 {
    ps2_vu::trig::cos_f32(rad)
}

#[inline]
pub fn set_camera(pos: [f32; 3], target: [f32; 3]) {
    rt::with_app(|app| app.camera.look_at(pos, target));
}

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

// --- 2D Images, Sprites & Fonts ---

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
