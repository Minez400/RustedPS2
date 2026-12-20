//! Font handles, error types, draw descriptors, and built-in 5x7 text measurement helpers.

use ps2_formats::Rgba32;

use crate::texture::TextureError;

pub const MAX_FONT_SLOTS: usize = 4;
pub const MAX_GLYPHS_PER_FONT: usize = 192;

/// Generational handle to a resident font (`FontHandle::DEFAULT` targets the built-in 5x7 ASCII font).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontHandle {
    index: u16,
    generation: u16,
}

impl FontHandle {
    pub const DEFAULT: Self = Self {
        index: u16::MAX,
        generation: 0,
    };

    #[inline]
    pub const fn from_raw_parts(index: u16, generation: u16) -> Self {
        Self { index, generation }
    }

    #[inline]
    pub const fn index(self) -> usize {
        self.index as usize
    }

    #[inline]
    pub const fn generation(self) -> u16 {
        self.generation
    }

    #[inline]
    pub const fn is_default(self) -> bool {
        self.index == u16::MAX
    }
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
    pub generation: u16,
    pub hash: u64,
    pub tex_slot_idx: usize,
    pub tex_generation: u16,
    pub pinned: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct FontSlotTarget {
    pub slot_idx: usize,
    pub preserve_gen: Option<u16>,
    pub tex_slot_override: Option<(usize, Option<u16>)>,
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
    pub outline: Option<Rgba32>,
}

impl TextStyle {
    #[inline]
    pub const fn new(color: Rgba32) -> Self {
        Self {
            scale: 1.0,
            align: TextAlign::Left,
            color,
            shadow: false,
            outline: None,
        }
    }

    #[inline]
    pub const fn color(mut self, color: Rgba32) -> Self {
        self.color = color;
        self
    }

    #[inline]
    pub const fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    #[inline]
    pub const fn align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    #[inline]
    pub const fn center(mut self) -> Self {
        self.align = TextAlign::Center;
        self
    }

    #[inline]
    pub const fn right(mut self) -> Self {
        self.align = TextAlign::Right;
        self
    }

    #[inline]
    pub const fn shadow(mut self) -> Self {
        self.shadow = true;
        self
    }

    #[inline]
    pub const fn outline(mut self, color: Rgba32) -> Self {
        self.outline = Some(color);
        self
    }
}

impl Default for TextStyle {
    fn default() -> Self {
        Self::new(Rgba32::WHITE)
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
