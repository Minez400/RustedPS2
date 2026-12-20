//! Offline TrueType / OpenType (`.ttf`/`.otf`) -> `.ps2font` rasterizer & atlas packer.
//!
//! Uses `fontdue` on the host, packs glyphs with a mandatory `1px` transparent anti-bleeding
//! gutter into a `PSMT4` (16-level alpha ramp) or `PSMT8` swizzled GS `.ps2tex` atlas, and
//! emits a 16-byte aligned binary `.ps2font` supporting ASCII + Latin-1 PT-BR Unicode.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use ps2_formats::{PixelStorageMode, Ps2FontHeader, Ps2GlyphMetric, Ps2TexHeader};
use ps2_gs::swizzle::swizzle_psmt8_to_psmct32;

use crate::texture::CookedTexture;

/// Printable ASCII (`0x20..=0x7E`) + standard Portuguese (PT-BR) Latin-1 characters.
pub const DEFAULT_CHARSET_PTBR: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~áàâãéêíóôõúüçñÁÀÂÃÉÊÍÓÔÕÚÜÇÑªº°¡¿•";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontCookOptions {
    pub pixel_height: u16,
    pub line_height: u16,
    pub ascent: i16,
    /// When `true` (default), packs 16-level monochrome alpha in `PSMT4` (0.5 byte/px = 8 KB per 128x128 atlas).
    pub use_psmt4: bool,
}

impl Default for FontCookOptions {
    fn default() -> Self {
        Self {
            pixel_height: 20,
            line_height: 24,
            ascent: 17,
            use_psmt4: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct GlyphRasterInput {
    pub ch: char,
    pub width: u16,
    pub height: u16,
    pub bearing_x: i16,
    pub bearing_y: i16,
    pub advance_x: u16,
    pub alpha: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct CookedFont {
    pub header: Ps2FontHeader,
    pub glyphs: Vec<Ps2GlyphMetric>,
    pub atlas_width: u16,
    pub atlas_height: u16,
    pub bytes: Vec<u8>,
}

struct PlacedAtlas {
    width: u16,
    height: u16,
    alpha_pixels: Vec<u8>,
    metrics: Vec<Ps2GlyphMetric>,
}

fn try_pack_atlas(sorted: &[&GlyphRasterInput], w: u16, h: u16) -> Option<PlacedAtlas> {
    let mut alpha_pixels = vec![0u8; (w as usize) * (h as usize)];
    let mut metrics = Vec::with_capacity(sorted.len());

    let mut cur_x = 1u16;
    let mut cur_y = 1u16;
    let mut row_h = 0u16;

    for g in sorted {
        let gw = g.width;
        let gh = g.height;
        if gw == 0 || gh == 0 {
            metrics.push(Ps2GlyphMetric {
                codepoint: g.ch as u32,
                u0: 0,
                v0: 0,
                u1: 0,
                v1: 0,
                width: 0,
                height: 0,
                bearing_x: g.bearing_x,
                bearing_y: g.bearing_y,
                advance_x: g.advance_x,
                reserved: 0,
            });
            continue;
        }
        if cur_x + gw + 1 > w {
            cur_x = 1;
            cur_y = cur_y.checked_add(row_h.max(1) + 1)?;
            row_h = 0;
        }
        if cur_x + gw + 1 > w || cur_y + gh + 1 > h {
            return None;
        }
        let expected_len = (gw as usize) * (gh as usize);
        if g.alpha.len() < expected_len {
            return None;
        }
        for row in 0..(gh as usize) {
            let src_start = row * (gw as usize);
            let dst_start = ((cur_y as usize) + row) * (w as usize) + (cur_x as usize);
            alpha_pixels[dst_start..dst_start + (gw as usize)]
                .copy_from_slice(&g.alpha[src_start..src_start + (gw as usize)]);
        }
        metrics.push(Ps2GlyphMetric {
            codepoint: g.ch as u32,
            u0: cur_x,
            v0: cur_y,
            u1: cur_x + gw,
            v1: cur_y + gh,
            width: gw,
            height: gh,
            bearing_x: g.bearing_x,
            bearing_y: g.bearing_y,
            advance_x: g.advance_x,
            reserved: 0,
        });
        cur_x += gw + 1;
        row_h = row_h.max(gh);
    }

    Some(PlacedAtlas {
        width: w,
        height: h,
        alpha_pixels,
        metrics,
    })
}

fn build_alpha_cooked_tex(alpha: &[u8], w: u16, h: u16, use_psmt4: bool) -> CookedTexture {
    if use_psmt4 {
        let clut_rgba: Vec<[u8; 4]> = (0..16)
            .map(|i| {
                let a_gs = (((i as u16) * 0x80 + 7) / 15).min(0x80) as u8;
                [255, 255, 255, a_gs]
            })
            .collect();
        let mut packed = Vec::with_capacity(alpha.len() / 2);
        for pair in alpha.as_chunks::<2>().0 {
            let lo = ((((pair[0] as u16) * 15 + 127) / 255) & 0x0F) as u8;
            let hi = ((((pair[1] as u16) * 15 + 127) / 255) & 0x0F) as u8;
            packed.push(lo | (hi << 4));
        }
        CookedTexture {
            header: Ps2TexHeader::new(w, h, PixelStorageMode::Psmt4, false, 1),
            clut_rgba,
            pixel_data: packed,
        }
    } else {
        let mut clut_rgba = vec![[255u8, 255u8, 255u8, 0u8]; 256];
        for (i, c) in clut_rgba.iter_mut().enumerate() {
            c[3] = (((i as u16) * 0x80 + 127) / 255).min(0x80) as u8;
        }
        let mut swizzled = vec![0u8; alpha.len()];
        let ok = swizzle_psmt8_to_psmct32(alpha, &mut swizzled, w as usize, h as usize);
        CookedTexture {
            header: Ps2TexHeader::new(w, h, PixelStorageMode::Psmt8, ok, 1),
            clut_rgba,
            pixel_data: if ok { swizzled } else { alpha.to_vec() },
        }
    }
}

/// Packs pre-rasterized glyphs (`1px` transparent gutter, sorted Unicode table) into `.ps2font`.
pub fn pack_glyphs_to_ps2font(
    inputs: &[GlyphRasterInput],
    opts: FontCookOptions,
) -> Result<CookedFont, String> {
    if inputs.is_empty() {
        return Err("cannot cook empty glyph list".into());
    }
    let mut sorted: Vec<&GlyphRasterInput> = inputs.iter().collect();
    sorted.sort_by_key(|g| g.ch as u32);
    sorted.dedup_by_key(|g| g.ch as u32);

    const CANDIDATE_DIMS: [(u16, u16); 9] = [
        (64, 64),
        (128, 64),
        (128, 128),
        (256, 128),
        (256, 256),
        (512, 256),
        (512, 512),
        (1024, 512),
        (1024, 1024),
    ];

    let placed = CANDIDATE_DIMS
        .iter()
        .find_map(|&(w, h)| try_pack_atlas(&sorted, w, h))
        .ok_or_else(|| "glyphs exceed maximum 1024x1024 GS font atlas".to_string())?;

    let cooked_tex =
        build_alpha_cooked_tex(&placed.alpha_pixels, placed.width, placed.height, opts.use_psmt4);
    let tex_bytes = cooked_tex.to_bytes();

    let count = u16::try_from(placed.metrics.len())
        .map_err(|_| "glyph count exceeds u16 limit".to_string())?;
    let header = Ps2FontHeader::new(count, opts.pixel_height, opts.line_height, opts.ascent);

    let table_len = (count as usize) * Ps2GlyphMetric::SIZE;
    let tex_offset = (Ps2FontHeader::SIZE + table_len).next_multiple_of(16);
    let mut bytes = Vec::with_capacity(tex_offset + tex_bytes.len());
    bytes.extend_from_slice(&header.to_le_bytes());
    for g in &placed.metrics {
        bytes.extend_from_slice(&g.to_le_bytes());
    }
    bytes.resize(tex_offset, 0);
    bytes.extend_from_slice(&tex_bytes);

    Ok(CookedFont {
        header,
        glyphs: placed.metrics,
        atlas_width: placed.width,
        atlas_height: placed.height,
        bytes,
    })
}

/// Rasterizes raw `.ttf`/`.otf` font bytes via `fontdue` and cooks into a `.ps2font` binary.
pub fn cook_ttf_bytes_to_ps2font(
    ttf_bytes: &[u8],
    pixel_height: u16,
    charset: &str,
    use_psmt4: bool,
) -> Result<CookedFont, String> {
    let font = fontdue::Font::from_bytes(ttf_bytes, fontdue::FontSettings::default())
        .map_err(|e| format!("failed to parse TTF/OTF font: {e}"))?;

    let px = (pixel_height.max(6)) as f32;
    let (line_height, ascent) = font
        .horizontal_line_metrics(px)
        .map(|m| {
            (
                m.new_line_size.ceil().max(px) as u16,
                m.ascent.ceil() as i16,
            )
        })
        .unwrap_or(((px * 1.25).ceil() as u16, px as i16));

    let mut unique_chars = BTreeSet::new();
    unique_chars.insert(' ');
    for ch in charset.chars() {
        unique_chars.insert(ch);
    }

    let mut inputs = Vec::with_capacity(unique_chars.len());
    for ch in unique_chars {
        let (metrics, bitmap) = font.rasterize(ch, px);
        if metrics.width > 1022 || metrics.height > 1022 {
            return Err(format!(
                "glyph '{ch}' ({}x{}) exceeds maximum 1022x1022 atlas tile size",
                metrics.width, metrics.height
            ));
        }
        inputs.push(GlyphRasterInput {
            ch,
            width: metrics.width as u16,
            height: metrics.height as u16,
            bearing_x: metrics.xmin as i16,
            bearing_y: metrics.ymin as i16,
            advance_x: metrics.advance_width.round().max(0.0) as u16,
            alpha: bitmap,
        });
    }

    pack_glyphs_to_ps2font(
        &inputs,
        FontCookOptions {
            pixel_height: pixel_height.max(6),
            line_height,
            ascent,
            use_psmt4,
        },
    )
}

/// Loads a `.ttf`/`.otf` file from disk and cooks it into a `.ps2font` with ASCII + PT-BR support.
pub fn cook_ttf_file_to_ps2font(
    path: &Path,
    pixel_height: u16,
    use_psmt4: bool,
) -> Result<CookedFont, String> {
    let bytes =
        fs::read(path).map_err(|e| format!("failed to read font '{}': {e}", path.display()))?;
    cook_ttf_bytes_to_ps2font(&bytes, pixel_height, DEFAULT_CHARSET_PTBR, use_psmt4)
}
