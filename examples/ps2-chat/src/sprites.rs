//! Typed UV regions and drawing helpers for `assets/chat_atlas.png` (256x128).

use ps2::prelude::*;

pub type Region = [u16; 4];

pub const LOGO: Region = [0, 0, 32, 32];
pub const LOCK: Region = [32, 0, 48, 16];
pub const SIGNAL: Region = [48, 0, 64, 16];
pub const MC: Region = [64, 0, 80, 16];
pub const USER: Region = [80, 0, 96, 16];
pub const ROOM: Region = [96, 0, 112, 16];
pub const KEY: Region = [112, 0, 128, 16];
pub const GLOBE: Region = [128, 0, 144, 16];
pub const PORT: Region = [144, 0, 160, 16];
pub const WARN: Region = [176, 0, 192, 16];
pub const EYE: Region = [192, 0, 208, 16];
pub const SOUND_ON: Region = [208, 0, 224, 16];
pub const SOUND_OFF: Region = [224, 0, 240, 16];

pub const BTN_CROSS: Region = [32, 16, 48, 32];
pub const BTN_CIRCLE: Region = [48, 16, 64, 32];
pub const BTN_SQUARE: Region = [64, 16, 80, 32];
pub const BTN_TRIANGLE: Region = [80, 16, 96, 32];
pub const BTN_DPAD: Region = [96, 16, 112, 32];
pub const BTN_START: Region = [112, 16, 128, 32];
pub const BTN_SELECT: Region = [128, 16, 144, 32];

pub const AVATARS: [Region; 6] = [
    [0, 32, 24, 56],
    [24, 32, 48, 56],
    [48, 32, 72, 56],
    [72, 32, 96, 56],
    [96, 32, 120, 56],
    [120, 32, 144, 56],
];

pub const EMBLEM: Region = [0, 64, 48, 112];

pub const SPINNER: [Region; 4] = [
    [48, 64, 64, 80],
    [64, 64, 80, 80],
    [80, 64, 96, 80],
    [96, 64, 112, 80],
];

static CHAT_FONT_BYTES: &[u8] = include_bytes!("../assets/chat_ui.ps2font");

#[derive(Clone, Copy)]
pub struct ChatAtlas {
    tex: TextureHandle,
    pub font: FontHandle,
}

impl ChatAtlas {
    pub fn load() -> Self {
        let tex = try_load_image("chat_atlas.png").unwrap_or(TextureHandle::INVALID);
        let font = try_load_font_pinned("chat_ui", CHAT_FONT_BYTES).unwrap_or(FontHandle::DEFAULT);
        Self { tex, font }
    }

    #[inline]
    pub fn text(&self, x: f32, y: f32, color: Rgba32, msg: &str) {
        Draw::batch(|d| {
            d.text_styled(self.font, x, y, TextStyle::new(color), msg);
        });
    }

    #[inline]
    pub fn text_fmt(&self, x: f32, y: f32, color: Rgba32, args: core::fmt::Arguments<'_>) {
        Draw::batch(|d| {
            d.text_styled_fmt(self.font, x, y, TextStyle::new(color), args);
        });
    }

    #[inline]
    pub fn text_width(&self, msg: &str) -> f32 {
        measure_text(self.font, 1.0, msg).0
    }

    #[inline]
    pub fn draw(&self, region: Region, x: f32, y: f32, w: f32, h: f32) {
        if self.tex == TextureHandle::INVALID {
            return;
        }
        Sprite::region(self.tex, region)
            .at(x, y)
            .size(w, h)
            .tint(Color::NEUTRAL_TINT)
            .draw();
    }

    #[inline]
    pub fn draw_tinted(&self, region: Region, x: f32, y: f32, w: f32, h: f32, tint: Rgba32) {
        if self.tex == TextureHandle::INVALID {
            return;
        }
        Sprite::region(self.tex, region)
            .at(x, y)
            .size(w, h)
            .tint(tint)
            .draw();
    }

    #[inline]
    pub fn draw_spinner(&self, tick: u32, x: f32, y: f32, size: f32) {
        let frame = ((tick / 8) as usize) % SPINNER.len();
        self.draw(SPINNER[frame], x, y, size, size);
    }
}

/// Deterministic FNV-1a hash mapping any username to one of the 6 pixel-art avatars.
pub fn avatar_for_user(name: &str) -> Region {
    let mut h: u32 = 0x811C_9DC5;
    for &b in name.as_bytes() {
        h ^= u32::from(b.to_ascii_lowercase());
        h = h.wrapping_mul(0x0100_0193);
    }
    AVATARS[(h as usize) % AVATARS.len()]
}
