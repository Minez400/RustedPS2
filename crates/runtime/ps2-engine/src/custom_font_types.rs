//! Font handles, error types, draw descriptors, and built-in 5x7 text measurement helpers.

use ps2_formats::Rgba32;

use crate::texture::TextureError;

pub const MAX_FONT_SLOTS: usize = 4;
pub const MAX_GLYPHS_PER_FONT: usize = 192;

/// Handle to a resident font (`FontHandle::DEFAULT` targets the built-in 5x7 ASCII font).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontHandle(pub u16);

impl FontHandle {
    pub const DEFAULT: Self = Self(u16::MAX);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontError {
    InvalidFormat,
    CacheFull,
    TooManyGlyphs,
    NotFound,
    Texture(TextureError),
}

impl From<TextureError> for FontError {
    fn from(value: TextureError) -> Self {
        Self::Texture(value)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontReloadEntry {
    pub slot_idx: usize,
    pub hash: u64,
    pub tex_slot_idx: usize,
    pub pinned: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct FontSlotTarget {
    pub slot_idx: usize,
    pub tex_slot_override: Option<usize>,
    pub hash: u64,
    pub pinned: bool,
}

#[derive(Clone, Copy)]
pub struct FontDrawDesc<'a> {
    pub handle: FontHandle,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub align: TextAlign,
    pub color: Rgba32,
    pub text: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct TextStyle {
    pub scale: f32,
    pub align: TextAlign,
    pub color: Rgba32,
    pub shadow: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            scale: 1.0,
            align: TextAlign::Left,
            color: Rgba32::WHITE,
            shadow: false,
        }
    }
}

pub(crate) fn measure_builtin_5x7(scale: f32, text: &str) -> (f32, f32) {
    let step_x = 6.0 * scale;
    let line_h = 10.0 * scale;
    let mut max_w = 0.0f32;
    let mut lines = 0.0f32;
    for line in text.split('\n') {
        let w = (line.chars().count() as f32) * step_x;
        if w > max_w {
            max_w = w;
        }
        lines += 1.0;
    }
    (max_w, lines.max(1.0) * line_h)
}
