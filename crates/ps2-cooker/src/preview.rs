//! Decodes `.png`/`.jpg`/`.bmp`/`.tga`, cooked `.ps2tex`, and cooked `.ps2font` files
//! into RGBA8 preview images for RustedPS2 Studio's visual asset inspector.

use std::fs;
use std::path::Path;

use ps2_formats::{PixelStorageMode, Ps2FontView, Ps2TexHeader};
use ps2_gs::swizzle::unswizzle_psmct32_to_psmt8;

#[derive(Clone, Debug)]
pub struct AssetPreviewRgba {
    pub width: u16,
    pub height: u16,
    pub rgba: Vec<u8>,
    pub summary: String,
}

#[inline]
fn gs_alpha_to_u8(gs_alpha: u8) -> u8 {
    (((gs_alpha as u16) * 255 + 64) / 128).min(255) as u8
}

/// Decodes an image, cooked `.ps2tex`, or cooked `.ps2font` file on disk into RGBA8 preview pixels.
pub fn decode_asset_preview_file(path: &Path) -> Result<AssetPreviewRgba, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let bytes = fs::read(path).map_err(|e| format!("failed reading '{}': {e}", path.display()))?;

    match ext.as_str() {
        "ps2tex" => decode_ps2tex_to_rgba(&bytes),
        "ps2font" => decode_ps2font_to_rgba(&bytes),
        "png" | "jpg" | "jpeg" | "bmp" | "tga" => {
            let img = image::load_from_memory(&bytes)
                .map_err(|e| format!("image decode failed for '{}': {e}", path.display()))?
                .to_rgba8();
            let (w, h) = img.dimensions();
            Ok(AssetPreviewRgba {
                width: w.min(u16::MAX as u32) as u16,
                height: h.min(u16::MAX as u32) as u16,
                rgba: img.into_raw(),
                summary: format!("Source Image ({w}x{h} RGBA8)"),
            })
        }
        other => Err(format!("no visual preview available for '.{other}'")),
    }
}

/// Decodes raw `.ps2tex` bytes (unswizzling `PSMT8` and unpacking `PSMT4` CLUTs) into cropped RGBA8.
pub fn decode_ps2tex_to_rgba(bytes: &[u8]) -> Result<AssetPreviewRgba, String> {
    let hdr = Ps2TexHeader::from_le_bytes(bytes).map_err(|e| format!("invalid .ps2tex: {e:?}"))?;
    let clut_entries: usize = match hdr.psm {
        PixelStorageMode::Psmt8 => 256,
        PixelStorageMode::Psmt4 => 16,
        PixelStorageMode::Psmct32 => 0,
        other => return Err(format!("unsupported preview PSM {other:?}")),
    };
    let clut_bytes = clut_entries * 4;
    let pw = hdr.width as usize;
    let ph = hdr.height as usize;
    if pw == 0 || ph == 0 {
        return Err("invalid 0x0 .ps2tex dimensions".into());
    }
    let px_count = pw
        .checked_mul(ph)
        .ok_or_else(|| "overflow in .ps2tex pixel count".to_string())?;
    let px_bytes = match hdr.psm {
        PixelStorageMode::Psmct32 => px_count
            .checked_mul(4)
            .ok_or_else(|| "overflow in .ps2tex byte size".to_string())?,
        PixelStorageMode::Psmt8 => px_count,
        PixelStorageMode::Psmt4 => px_count.div_ceil(2),
        _ => return Err("unsupported .ps2tex PSM".into()),
    };
    let end = Ps2TexHeader::SIZE
        .checked_add(clut_bytes)
        .and_then(|v| v.checked_add(px_bytes))
        .ok_or_else(|| "overflow in .ps2tex payload length".to_string())?;
    if bytes.len() < end {
        return Err("truncated .ps2tex payload".into());
    }

    let clut_slice = &bytes[Ps2TexHeader::SIZE..Ps2TexHeader::SIZE + clut_bytes];
    let pix_slice = &bytes[Ps2TexHeader::SIZE + clut_bytes..end];

    let mut full_rgba = vec![0u8; px_count * 4];
    match hdr.psm {
        PixelStorageMode::Psmct32 => {
            for (i, px) in pix_slice.as_chunks::<4>().0.iter().enumerate() {
                let d = i * 4;
                full_rgba[d] = px[0];
                full_rgba[d + 1] = px[1];
                full_rgba[d + 2] = px[2];
                full_rgba[d + 3] = gs_alpha_to_u8(px[3]);
            }
        }
        PixelStorageMode::Psmt8 => {
            let mut linear = vec![0u8; px_count];
            if hdr.swizzled != 0 {
                if !unswizzle_psmct32_to_psmt8(pix_slice, &mut linear, pw, ph) {
                    return Err("failed to unswizzle PSMT8 texture".into());
                }
            } else {
                linear.copy_from_slice(pix_slice);
            }
            for (i, &idx) in linear.iter().enumerate() {
                let c = (idx as usize) * 4;
                let d = i * 4;
                full_rgba[d] = clut_slice[c];
                full_rgba[d + 1] = clut_slice[c + 1];
                full_rgba[d + 2] = clut_slice[c + 2];
                full_rgba[d + 3] = gs_alpha_to_u8(clut_slice[c + 3]);
            }
        }
        PixelStorageMode::Psmt4 => {
            for (byte_i, &b) in pix_slice.iter().enumerate() {
                let idx_lo = (b & 0x0F) as usize;
                let idx_hi = ((b >> 4) & 0x0F) as usize;
                for (sub, idx) in [(0, idx_lo), (1, idx_hi)] {
                    let c = idx * 4;
                    let d = (byte_i * 2 + sub) * 4;
                    if d + 3 < full_rgba.len() {
                        full_rgba[d] = clut_slice[c];
                        full_rgba[d + 1] = clut_slice[c + 1];
                        full_rgba[d + 2] = clut_slice[c + 2];
                        full_rgba[d + 3] = gs_alpha_to_u8(clut_slice[c + 3]);
                    }
                }
            }
        }
        _ => {}
    }

    let (cw, ch) = hdr.content_dimensions();
    let out_w = (cw as usize).min(pw).max(1);
    let out_h = (ch as usize).min(ph).max(1);
    let cropped = if out_w == pw && out_h == ph {
        full_rgba
    } else {
        let mut out = vec![0u8; out_w * out_h * 4];
        for y in 0..out_h {
            let src_row = &full_rgba[y * pw * 4..y * pw * 4 + out_w * 4];
            let dst_row = &mut out[y * out_w * 4..(y + 1) * out_w * 4];
            dst_row.copy_from_slice(src_row);
        }
        out
    };

    Ok(AssetPreviewRgba {
        width: out_w as u16,
        height: out_h as u16,
        rgba: cropped,
        summary: format!(
            ".ps2tex {:?} | Content {}x{} (VRAM {}x{}, swizzled={})",
            hdr.psm, out_w, out_h, hdr.width, hdr.height, hdr.swizzled != 0
        ),
    })
}

/// Decodes a cooked `.ps2font` atlas into RGBA8 for Studio Font Inspector preview.
pub fn decode_ps2font_to_rgba(bytes: &[u8]) -> Result<AssetPreviewRgba, String> {
    let view = Ps2FontView::parse(bytes).map_err(|e| format!("invalid .ps2font: {e:?}"))?;
    let mut atlas = decode_ps2tex_to_rgba(view.tex_bytes())?;
    atlas.summary = format!(
        ".ps2font | {} glyphs | {}px (line {}px) | Atlas {}x{}",
        view.header.glyph_count,
        view.header.pixel_height,
        view.header.line_height,
        atlas.width,
        atlas.height
    );
    Ok(atlas)
}

#[cfg(test)]
mod tests {
    use super::decode_ps2tex_to_rgba;
    use crate::texture::{
        cook_rgba_to_ps2tex_npot, TextureCookOptions, TextureTargetFormat,
    };

    #[test]
    fn decodes_npot_ps2tex_back_to_exact_cropped_rgba() {
        let w = 20u16;
        let h = 12u16;
        let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
        for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            px[0] = ((i * 7) % 255) as u8;
            px[1] = 180;
            px[2] = 90;
            px[3] = 255;
        }
        let cooked = cook_rgba_to_ps2tex_npot(
            &rgba,
            w,
            h,
            TextureCookOptions::default(),
            TextureTargetFormat::Auto,
        )
        .unwrap();
        let decoded = decode_ps2tex_to_rgba(&cooked.to_bytes()).unwrap();
        assert_eq!(decoded.width, w);
        assert_eq!(decoded.height, h);
        assert_eq!(decoded.rgba.len(), rgba.len());
    }
}
