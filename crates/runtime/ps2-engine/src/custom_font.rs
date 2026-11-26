//! Runtime Unicode/PT-BR `.ps2font` loader, metrics measurer, and GS alpha-blended text renderer.

use ps2_formats::{fnv1a_64, Align16, Ps2FontHeader, Ps2FontView, Ps2GlyphMetric, Rgba32};
use ps2_gs::tex_regs::{encode_alpha, encode_clamp, AlphaConfig, ClampMode};
use ps2_gs::vram::VramAllocator;
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{coord_to_gs_fixed4, encode_xyz2, GsPrimConfig, GsPrimType, GsReg, GsTestConfig};

use crate::texture::{TextureCache, TextureError, TextureHandle};
use crate::ui::{encode_uv, UiContext};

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

#[derive(Clone, Copy, Debug)]
pub struct FontReloadEntry {
    pub slot_idx: usize,
    pub hash: u64,
    pub tex_slot_idx: usize,
    pub pinned: bool,
}

impl From<TextureError> for FontError {
    fn from(value: TextureError) -> Self {
        Self::Texture(value)
    }
}

#[derive(Clone, Copy)]
struct FontSlot {
    hash: u64,
    header: Ps2FontHeader,
    tex: TextureHandle,
    glyph_len: usize,
    glyphs: [Ps2GlyphMetric; MAX_GLYPHS_PER_FONT],
    valid: bool,
}

impl FontSlot {
    const EMPTY: Self = Self {
        hash: 0,
        header: Ps2FontHeader {
            magic: *b"P2FN",
            version: 1,
            glyph_count: 0,
            pixel_height: 16,
            line_height: 20,
            ascent: 14,
            flags: 0,
        },
        tex: TextureHandle(0),
        glyph_len: 0,
        glyphs: [Ps2GlyphMetric {
            codepoint: 0,
            u0: 0,
            v0: 0,
            u1: 0,
            v1: 0,
            width: 0,
            height: 0,
            bearing_x: 0,
            bearing_y: 0,
            advance_x: 0,
            reserved: 0,
        }; MAX_GLYPHS_PER_FONT],
        valid: false,
    };

    fn find_glyph(&self, ch: char) -> Option<Ps2GlyphMetric> {
        let target = ch as u32;
        let mut lo = 0usize;
        let mut hi = self.glyph_len;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let g = self.glyphs[mid];
            if g.codepoint == target {
                return Some(g);
            } else if g.codepoint < target {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        None
    }
}

/// Fixed-capacity custom `.ps2font` registry (zero heap allocations, zero dangling lifetimes).
pub struct FontCache<const SLOTS: usize = MAX_FONT_SLOTS> {
    slots: [FontSlot; SLOTS],
}

impl<const SLOTS: usize> FontCache<SLOTS> {
    pub const fn new() -> Self {
        Self {
            slots: [FontSlot::EMPTY; SLOTS],
        }
    }

    pub fn clear_all(&mut self) {
        let mut i = 0;
        while i < SLOTS {
            self.slots[i].valid = false;
            i += 1;
        }
    }

    pub fn snapshot_active<const TEX_MAX: usize>(
        &self,
        textures: &TextureCache<TEX_MAX>,
        out: &mut [FontReloadEntry; SLOTS],
    ) -> usize {
        let mut count = 0usize;
        let mut i = 0usize;
        while i < SLOTS {
            if self.slots[i].valid {
                let tex_idx = self.slots[i].tex.0 as usize;
                let pinned = textures
                    .get(self.slots[i].tex)
                    .map(|info| info.pinned)
                    .unwrap_or(false);
                out[count] = FontReloadEntry {
                    slot_idx: i,
                    hash: self.slots[i].hash,
                    tex_slot_idx: tex_idx,
                    pinned,
                };
                count += 1;
            }
            i += 1;
        }
        count
    }

    pub fn find_by_hash(&self, hash: u64) -> Option<FontHandle> {
        let mut i = 0;
        while i < SLOTS {
            if self.slots[i].valid && self.slots[i].hash == hash {
                return Some(FontHandle(i as u16));
            }
            i += 1;
        }
        None
    }

    pub fn load_ps2font_bytes<const TEX_MAX: usize>(
        &mut self,
        name: &str,
        bytes: &[u8],
        pinned: bool,
        textures: &mut TextureCache<TEX_MAX>,
        vram: &mut VramAllocator,
        clut_staging: &mut Align16<[u32; 256]>,
    ) -> Result<FontHandle, FontError> {
        let hash = fnv1a_64(name);
        self.load_ps2font_by_hash(hash, bytes, pinned, textures, vram, clut_staging)
    }

    pub fn load_ps2font_by_hash<const TEX_MAX: usize>(
        &mut self,
        hash: u64,
        bytes: &[u8],
        pinned: bool,
        textures: &mut TextureCache<TEX_MAX>,
        vram: &mut VramAllocator,
        clut_staging: &mut Align16<[u32; 256]>,
    ) -> Result<FontHandle, FontError> {
        if let Some(existing) = self.find_by_hash(hash) {
            return Ok(existing);
        }
        let free_idx = (0..SLOTS)
            .find(|&idx| !self.slots[idx].valid)
            .ok_or(FontError::CacheFull)?;
        self.load_ps2font_into_slots(
            FontSlotTarget {
                slot_idx: free_idx,
                tex_slot_override: None,
                hash,
                pinned,
            },
            bytes,
            textures,
            vram,
            clut_staging,
        )
    }

    pub fn load_ps2font_into_slots<const TEX_MAX: usize>(
        &mut self,
        target: FontSlotTarget,
        bytes: &[u8],
        textures: &mut TextureCache<TEX_MAX>,
        vram: &mut VramAllocator,
        clut_staging: &mut Align16<[u32; 256]>,
    ) -> Result<FontHandle, FontError> {
        if target.slot_idx >= SLOTS {
            return Err(FontError::CacheFull);
        }
        let view = Ps2FontView::parse(bytes).map_err(|_| FontError::InvalidFormat)?;
        let count = view.header.glyph_count as usize;
        if count > MAX_GLYPHS_PER_FONT {
            return Err(FontError::TooManyGlyphs);
        }

        let tex_hash = target.hash ^ 0x464F_4E54_5F54_4558;
        let tex = match target.tex_slot_override {
            Some(tex_slot) => textures.load_ps2tex_into_slot(
                tex_slot,
                tex_hash,
                view.tex_bytes(),
                target.pinned,
                vram,
                clut_staging,
            )?,
            None => textures.load_ps2tex_by_hash(
                tex_hash,
                view.tex_bytes(),
                target.pinned,
                vram,
                clut_staging,
            )?,
        };

        let slot = &mut self.slots[target.slot_idx];
        slot.hash = target.hash;
        slot.header = view.header;
        slot.tex = tex;
        slot.glyph_len = count;
        let mut i = 0;
        while i < count {
            slot.glyphs[i] = view.glyph_at(i).ok_or(FontError::InvalidFormat)?;
            i += 1;
        }
        slot.valid = true;
        Ok(FontHandle(target.slot_idx as u16))
    }

    pub fn measure(&self, handle: FontHandle, scale: f32, text: &str) -> (f32, f32) {
        if handle == FontHandle::DEFAULT {
            return measure_builtin_5x7(scale, text);
        }
        let idx = handle.0 as usize;
        let Some(slot) = self.slots.get(idx).filter(|s| s.valid) else {
            return measure_builtin_5x7(scale, text);
        };
        let line_h = (slot.header.line_height as f32) * scale;
        let mut max_w: f32 = 0.0;
        let mut cur_w: f32 = 0.0;
        let mut lines: f32 = 1.0;

        for ch in text.chars() {
            if ch == '\n' {
                if cur_w > max_w {
                    max_w = cur_w;
                }
                cur_w = 0.0;
                lines += 1.0;
                continue;
            }
            if let Some(g) = slot.find_glyph(ch).or_else(|| slot.find_glyph('?')) {
                cur_w += (g.advance_x as f32) * scale;
            }
        }
        if cur_w > max_w {
            max_w = cur_w;
        }
        (max_w, lines * line_h)
    }

    /// Emits textured GS sprites for `text` supporting `\n`, PT-BR UTF-8, alignment, and chunk flushing.
    pub fn emit_text<const N: usize, const TEX_MAX: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        ui: &UiContext,
        textures: &TextureCache<TEX_MAX>,
        fallback_tex0: u64,
        desc: FontDrawDesc<'_>,
        mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
    ) {
        if desc.handle == FontHandle::DEFAULT {
            ui.draw_text(
                pkt,
                fallback_tex0,
                [desc.x, desc.y],
                desc.scale,
                desc.color,
                desc.text,
            );
            return;
        }
        let idx = desc.handle.0 as usize;
        let Some(slot) = self.slots.get(idx).filter(|s| s.valid) else {
            ui.draw_text(
                pkt,
                fallback_tex0,
                [desc.x, desc.y],
                desc.scale,
                desc.color,
                desc.text,
            );
            return;
        };
        let tex_info = textures.resolve_or_fallback(slot.tex);

        let setup_state = |p: &mut GifPacket<N>| {
            let _ = p.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
            let _ = p.push_ad(GsReg::Test1, GsTestConfig::alpha_greater(0x01).encode());
            let _ = p.push_ad(GsReg::Tex0_1, tex_info.tex0);
            let _ = p.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Clamp, ClampMode::Clamp));
            let prim = GsPrimConfig {
                textured: true,
                use_uv: true,
                alpha_blend: true,
                ..GsPrimConfig::flat(GsPrimType::Sprite)
            };
            let _ = p.push_ad(GsReg::Prim, prim.encode());
            let _ = p.push_ad(GsReg::Rgbaq, desc.color.to_gs_rgbaq(1.0));
        };
        setup_state(pkt);

        let line_h = (slot.header.line_height as f32) * desc.scale;
        let ascent = (slot.header.ascent as f32) * desc.scale;
        let mut cursor_y = desc.y;

        for line in desc.text.split('\n') {
            let line_w = self.measure_single_line(slot, desc.scale, line);
            let mut cursor_x = match desc.align {
                TextAlign::Left => desc.x,
                TextAlign::Center => desc.x - line_w * 0.5,
                TextAlign::Right => desc.x - line_w,
            };
            let baseline_y = cursor_y + ascent;

            for ch in line.chars() {
                let Some(g) = slot.find_glyph(ch).or_else(|| slot.find_glyph('?')) else {
                    continue;
                };
                if g.width > 0 && g.height > 0 {
                    if pkt.remaining() < 16 {
                        flush_if_needed(pkt);
                        setup_state(pkt);
                    }
                    let gx = cursor_x + (g.bearing_x as f32) * desc.scale;
                    let gy = baseline_y - ((g.bearing_y as f32) + (g.height as f32)) * desc.scale;
                    let gw = (g.width as f32) * desc.scale;
                    let gh = (g.height as f32) * desc.scale;
                    let _ = pkt.push_ad(GsReg::Uv, encode_uv(g.u0, g.v0));
                    let _ = pkt.push_ad(
                        GsReg::Xyz2,
                        encode_xyz2(
                            coord_to_gs_fixed4(gx, ui.origin_x),
                            coord_to_gs_fixed4(gy, ui.origin_y),
                            0,
                        ),
                    );
                    let _ = pkt.push_ad(GsReg::Uv, encode_uv(g.u1, g.v1));
                    let _ = pkt.push_ad(
                        GsReg::Xyz2,
                        encode_xyz2(
                            coord_to_gs_fixed4(gx + gw, ui.origin_x),
                            coord_to_gs_fixed4(gy + gh, ui.origin_y),
                            0,
                        ),
                    );
                }
                cursor_x += (g.advance_x as f32) * desc.scale;
            }
            cursor_y += line_h;
        }
    }

    fn measure_single_line(&self, slot: &FontSlot, scale: f32, line: &str) -> f32 {
        let mut w = 0.0f32;
        for ch in line.chars() {
            if let Some(g) = slot.find_glyph(ch).or_else(|| slot.find_glyph('?')) {
                w += (g.advance_x as f32) * scale;
            }
        }
        w
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontSlotTarget {
    pub slot_idx: usize,
    pub tex_slot_override: Option<usize>,
    pub hash: u64,
    pub pinned: bool,
}

impl<const SLOTS: usize> Default for FontCache<SLOTS> {
    fn default() -> Self {
        Self::new()
    }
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

fn measure_builtin_5x7(scale: f32, text: &str) -> (f32, f32) {
    let step_x = 6.0 * scale;
    let line_h = 10.0 * scale;
    let mut max_w = 0.0f32;
    let mut lines = 0.0f32;
    for line in text.split('\n') {
        let w = (line.len() as f32) * step_x;
        if w > max_w {
            max_w = w;
        }
        lines += 1.0;
    }
    (max_w, lines.max(1.0) * line_h)
}
