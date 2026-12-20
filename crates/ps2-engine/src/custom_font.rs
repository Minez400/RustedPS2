//! Runtime Unicode/PT-BR `.ps2font` loader, metrics measurer, and GS alpha-blended text renderer.

use ps2_formats::{fnv1a_64, Align16, Ps2FontHeader, Ps2FontView, Ps2GlyphMetric};
use ps2_gs::tex_regs::{encode_alpha, encode_clamp, AlphaConfig, ClampMode};
use ps2_gs::vram::VramAllocator;
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{coord_to_gs_fixed4, encode_xyz2, GsPrimConfig, GsPrimType, GsReg, GsTestConfig};

use crate::custom_font_types::measure_builtin_5x7;
pub use crate::custom_font_types::{
    FontDrawDesc, FontError, FontHandle, FontReloadEntry, FontSlotTarget, TextAlign, TextStyle,
    MAX_FONT_SLOTS, MAX_GLYPHS_PER_FONT,
};
use crate::texture::{TextureCache, TextureHandle};
use crate::ui::{encode_uv, BuiltinTextStyle, UiContext};

#[inline]
const fn next_gen(g: u16) -> u16 {
    let n = g.wrapping_add(1);
    if n == 0 { 1 } else { n }
}

#[derive(Clone, Copy)]
struct FontSlot {
    hash: u64,
    header: Ps2FontHeader,
    tex: TextureHandle,
    glyph_len: usize,
    glyphs: [Ps2GlyphMetric; MAX_GLYPHS_PER_FONT],
    /// Direct O(1) lookup table for printable ASCII (`0x20..=0x7F`); `u16::MAX` = absent.
    ascii_lut: [u16; 96],
    generation: u16,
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
        tex: TextureHandle::INVALID,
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
        ascii_lut: [u16::MAX; 96],
        generation: 1,
        valid: false,
    };

    #[inline]
    fn find_glyph(&self, ch: char) -> Option<Ps2GlyphMetric> {
        let target = ch as u32;
        if (0x20..=0x7F).contains(&target) {
            let idx = self.ascii_lut[(target - 0x20) as usize];
            return if idx != u16::MAX {
                Some(self.glyphs[idx as usize])
            } else {
                None
            };
        }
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

    /// Safe in-place initialization directly into a `MaybeUninit<Self>` slot (keeps ~19 KB off EE stack).
    pub fn init_in_place_slot(dst: &mut core::mem::MaybeUninit<Self>) -> &mut Self {
        // Safety: `init_in_place` initializes every field of `FontCache<SLOTS>`.
        unsafe {
            Self::init_in_place(dst.as_mut_ptr());
            dst.assume_init_mut()
        }
    }

    /// Initializes `FontCache<SLOTS>` directly in-place at `dst` field-by-field (zero stack temporaries).
    ///
    /// # Safety
    /// `dst` must be valid, properly aligned, and writable for `size_of::<Self>()` bytes.
    pub unsafe fn init_in_place(dst: *mut Self) {
        let mut i = 0;
        while i < SLOTS {
            unsafe {
                let slot = core::ptr::addr_of_mut!((*dst).slots[i]);
                core::ptr::addr_of_mut!((*slot).hash).write(0);
                core::ptr::addr_of_mut!((*slot).header).write(FontSlot::EMPTY.header);
                core::ptr::addr_of_mut!((*slot).tex).write(TextureHandle::INVALID);
                core::ptr::addr_of_mut!((*slot).glyph_len).write(0);
                core::ptr::addr_of_mut!((*slot).glyphs)
                    .cast::<u8>()
                    .write_bytes(0, MAX_GLYPHS_PER_FONT * core::mem::size_of::<Ps2GlyphMetric>());
                let mut k = 0;
                while k < 96 {
                    core::ptr::addr_of_mut!((*slot).ascii_lut[k]).write(u16::MAX);
                    k += 1;
                }
                core::ptr::addr_of_mut!((*slot).generation).write(1);
                core::ptr::addr_of_mut!((*slot).valid).write(false);
            }
            i += 1;
        }
    }

    pub fn clear_all(&mut self) {
        let mut i = 0;
        while i < SLOTS {
            if self.slots[i].valid {
                self.slots[i].valid = false;
                self.slots[i].generation = next_gen(self.slots[i].generation);
            }
            i += 1;
        }
    }

    #[inline]
    fn get_slot(&self, handle: FontHandle) -> Option<&FontSlot> {
        let idx = handle.index();
        self.slots
            .get(idx)
            .filter(|s| s.valid && s.generation == handle.generation())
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
                let tex = self.slots[i].tex;
                let pinned = textures
                    .get(tex)
                    .map(|info| info.pinned)
                    .unwrap_or(false);
                out[count] = FontReloadEntry {
                    slot_idx: i,
                    generation: self.slots[i].generation,
                    hash: self.slots[i].hash,
                    tex_slot_idx: tex.index(),
                    tex_generation: tex.generation(),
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
                return Some(FontHandle::from_raw_parts(i as u16, self.slots[i].generation));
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
                preserve_gen: None,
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

        // Validate EVERY glyph record BEFORE allocating VRAM or texture slots so malformed
        // `.ps2font` inputs never leak VRAM blocks.
        let mut is_sorted = true;
        let mut prev_cp = 0u32;
        for i in 0..count {
            let g = view.glyph_at(i).ok_or(FontError::InvalidFormat)?;
            if i > 0 && g.codepoint < prev_cp {
                is_sorted = false;
            }
            prev_cp = g.codepoint;
        }

        let tex_hash = target.hash ^ 0x464F_4E54_5F54_4558;
        let tex = match target.tex_slot_override {
            Some((tex_slot, tex_gen)) => textures.load_ps2tex_into_slot_ex(
                tex_slot,
                tex_gen,
                tex_hash,
                view.tex_bytes(),
                target.pinned,
                vram,
                clut_staging,
                None,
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
        for (i, dst) in slot.glyphs.iter_mut().enumerate().take(count) {
            *dst = view.glyph_at(i).ok_or(FontError::InvalidFormat)?;
        }
        // Guarantee ascending codepoint order for binary search in `find_glyph`.
        if !is_sorted {
            for i in 1..count {
                let key = slot.glyphs[i];
                let mut j = i;
                while j > 0 && slot.glyphs[j - 1].codepoint > key.codepoint {
                    slot.glyphs[j] = slot.glyphs[j - 1];
                    j -= 1;
                }
                slot.glyphs[j] = key;
            }
        }
        slot.ascii_lut = [u16::MAX; 96];
        for i in 0..count {
            let cp = slot.glyphs[i].codepoint;
            if (0x20..=0x7F).contains(&cp) {
                slot.ascii_lut[(cp - 0x20) as usize] = i as u16;
            }
        }
        if let Some(gen_override) = target.preserve_gen {
            slot.generation = gen_override;
        }
        slot.valid = true;
        Ok(FontHandle::from_raw_parts(
            target.slot_idx as u16,
            slot.generation,
        ))
    }

    pub fn measure(&self, handle: FontHandle, scale: f32, text: &str) -> (f32, f32) {
        if handle == FontHandle::DEFAULT {
            return measure_builtin_5x7(scale, text);
        }
        let Some(slot) = self.get_slot(handle) else {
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
            ui.draw_text_batched(
                pkt,
                fallback_tex0,
                [desc.x, desc.y],
                BuiltinTextStyle {
                    scale: desc.scale,
                    align: desc.align,
                    color: desc.color,
                    shadow: false,
                },
                desc.text,
                flush_if_needed,
            );
            return;
        }
        let Some(slot) = self.get_slot(desc.handle) else {
            ui.draw_text_batched(
                pkt,
                fallback_tex0,
                [desc.x, desc.y],
                BuiltinTextStyle {
                    scale: desc.scale,
                    align: desc.align,
                    color: desc.color,
                    shadow: false,
                },
                desc.text,
                flush_if_needed,
            );
            return;
        };
        let tex_info = textures.resolve_or_fallback(slot.tex);

        let setup_state = |p: &mut GifPacket<N>| {
            let _ = p.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
            let _ = p.push_ad(GsReg::Test1, GsTestConfig::alpha_greater(0x01).encode());
            let _ = p.push_ad(GsReg::Tex0_1, tex_info.tex0);
            let filt = u64::from(ui.text_bilinear);
            let _ = p.push_ad(GsReg::Tex1_1, 1u64 | (filt << 5) | (filt << 6));
            let _ = p.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Clamp, ClampMode::Clamp));
            let prim = GsPrimConfig {
                textured: true,
                use_uv: true,
                alpha_blend: true,
                ..GsPrimConfig::flat(GsPrimType::Sprite)
            };
            let _ = p.push_ad(GsReg::Prim, prim.encode());
            let _ = p.push_ad(GsReg::Rgbaq, desc.color.to_tint().to_gs_rgbaq(1.0));
        };
        if pkt.remaining() < 16 {
            flush_if_needed(pkt);
        }
        setup_state(pkt);

        let line_h = (slot.header.line_height as f32) * desc.scale;
        let ascent = (slot.header.ascent as f32) * desc.scale;
        let mut cursor_y = desc.y;

        for line in desc.text.split('\n') {
            let mut cursor_x = match desc.align {
                TextAlign::Left => desc.x,
                TextAlign::Center => desc.x - self.measure_single_line(slot, desc.scale, line) * 0.5,
                TextAlign::Right => desc.x - self.measure_single_line(slot, desc.scale, line),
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
        if pkt.remaining() < 2 {
            flush_if_needed(pkt);
        }
        let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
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

impl<const SLOTS: usize> Default for FontCache<SLOTS> {
    fn default() -> Self {
        Self::new()
    }
}
