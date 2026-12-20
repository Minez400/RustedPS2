//! Zero-allocation `#![no_std]` word wrapping, outline, and drop-shadow helpers for PS2 fonts.

use core::ops::Deref;

use ps2_formats::Rgba32;

/// Effect applied to bitmap or `.ps2font` text passes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextEffect {
    None,
    Shadow { color: Rgba32, offset_x: f32, offset_y: f32 },
    Outline { color: Rgba32, thickness: f32 },
}

pub struct EffectOffsetIter {
    offsets: [(f32, f32); 8],
    len: usize,
    idx: usize,
}

impl Iterator for EffectOffsetIter {
    type Item = (f32, f32);
    fn next(&mut self) -> Option<Self::Item> {
        if self.idx >= self.len {
            return None;
        }
        let item = self.offsets[self.idx];
        self.idx += 1;
        Some(item)
    }
}

impl TextEffect {
    pub fn pass_offsets(self) -> EffectOffsetIter {
        let mut iter = EffectOffsetIter {
            offsets: [(0.0, 0.0); 8],
            len: 0,
            idx: 0,
        };
        match self {
            Self::None => {}
            Self::Shadow {
                offset_x,
                offset_y,
                ..
            } => {
                iter.offsets[0] = (offset_x, offset_y);
                iter.len = 1;
            }
            Self::Outline { thickness, .. } => {
                let d = thickness.max(0.5);
                iter.offsets = [
                    (-d, 0.0),
                    (d, 0.0),
                    (0.0, -d),
                    (0.0, d),
                    (-d, -d),
                    (d, -d),
                    (-d, d),
                    (d, d),
                ];
                iter.len = 8;
            }
        }
        iter
    }

    pub const fn effect_color(self) -> Option<Rgba32> {
        match self {
            Self::None => None,
            Self::Shadow { color, .. } | Self::Outline { color, .. } => Some(color),
        }
    }
}

/// Fixed-capacity stack result for wrapped text slices.
pub struct WrappedLines<'a, const MAX_LINES: usize> {
    lines: [&'a str; MAX_LINES],
    len: usize,
}

impl<'a, const MAX_LINES: usize> WrappedLines<'a, MAX_LINES> {
    #[inline]
    pub const fn as_slice(&self) -> &[&'a str] {
        // Safe slice constructor via split_at
        let (head, _) = self.lines.split_at(self.len);
        head
    }
}

impl<'a, const MAX_LINES: usize> Deref for WrappedLines<'a, MAX_LINES> {
    type Target = [&'a str];
    #[inline]
    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

impl<'a, 'b, const MAX_LINES: usize> IntoIterator for &'b WrappedLines<'a, MAX_LINES> {
    type Item = &'b &'a str;
    type IntoIter = core::slice::Iter<'b, &'a str>;
    fn into_iter(self) -> Self::IntoIter {
        self.as_slice().iter()
    }
}

/// Wraps `text` into up to `MAX_LINES` slices respecting `max_width` using `measure_width`.
pub fn wrap_text_lines<'a, const MAX_LINES: usize>(
    text: &'a str,
    max_width: f32,
    mut measure_width: impl FnMut(&str) -> f32,
) -> WrappedLines<'a, MAX_LINES> {
    let mut lines = [""; MAX_LINES];
    let mut len = 0usize;
    if MAX_LINES == 0 {
        return WrappedLines { lines, len };
    }

    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            if len < MAX_LINES {
                lines[len] = "";
                len += 1;
            }
            continue;
        }
        let mut line_start = 0usize;
        let mut line_w = 0.0f32;
        let mut word_w = 0.0f32;
        let mut last_space_end: Option<usize> = None;
        let mut next_word_start: Option<usize> = None;
        let mut ch_buf = [0u8; 4];

        for (idx, ch) in raw_line.char_indices() {
            let char_end = idx + ch.len_utf8();
            let cw = measure_width(ch.encode_utf8(&mut ch_buf));
            if ch == ' ' {
                last_space_end = Some(idx);
                next_word_start = Some(char_end);
                line_w += cw;
                word_w = 0.0;
                continue;
            }
            line_w += cw;
            word_w += cw;
            if line_w > max_width && idx > line_start {
                if len >= MAX_LINES {
                    break;
                }
                if let (Some(sp), Some(ws)) = (last_space_end, next_word_start) {
                    if sp > line_start {
                        lines[len] = &raw_line[line_start..sp];
                        len += 1;
                        line_start = ws;
                        line_w = word_w;
                        last_space_end = None;
                        next_word_start = None;
                        continue;
                    }
                }
                lines[len] = &raw_line[line_start..idx];
                len += 1;
                line_start = idx;
                line_w = cw;
                word_w = cw;
                last_space_end = None;
                next_word_start = None;
            }
        }
        if line_start < raw_line.len() && len < MAX_LINES {
            lines[len] = raw_line[line_start..].trim_end();
            len += 1;
        }
    }

    WrappedLines { lines, len }
}
