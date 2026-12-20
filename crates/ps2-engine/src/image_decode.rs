//! Zero-allocation `#![no_std]` runtime image decoder (`PNG`, `JPEG`, `GIF`, `ICO`, `BMP`, `TGA` -> GS `PSMCT32` RGBA).

pub use crate::image_gif::decode_gif_to_gs_rgba;
pub use crate::image_ico::decode_ico_to_gs_rgba;
pub use crate::image_jpeg::{decode_jpeg_to_gs_rgba, decode_jpeg_with_max_dim};
pub use crate::image_png::{decode_png_to_gs_rgba, decode_png_to_gs_rgba_with_scratch};
pub use crate::image_scale::{
    downsample_rgba_into_stride, fit_dimensions, looks_like_image_bytes,
    pack_rgba_to_psmct16_dithered,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageDecodeError {
    UnsupportedFormat,
    InvalidHeader,
    UnsupportedBpp,
    BufferTooSmall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodedImageMeta {
    pub width: u16,
    pub height: u16,
    pub byte_len: usize,
}

#[inline]
pub(crate) const fn srgb_alpha_to_gs(a: u8) -> u8 {
    (((a as u16) * 128 + 127) / 255) as u8
}

/// Auto-detects `PNG`, `JPEG` (`SOF0`/`SOF1`/`SOF2`), `GIF`, `ICO`, `BMP`, or `TGA`
/// and decodes directly into GS `PSMCT32` RGBA (`[R, G, B, a_gs]`).
pub fn decode_image_auto(src: &[u8], dst: &mut [u8]) -> Result<DecodedImageMeta, ImageDecodeError> {
    if src.len() >= 8 && src[0..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        decode_png_to_gs_rgba(src, dst)
    } else if src.len() >= 3 && src[0] == 0xFF && src[1] == 0xD8 && src[2] == 0xFF {
        decode_jpeg_to_gs_rgba(src, dst)
    } else if src.len() >= 6 && (&src[0..6] == b"GIF87a" || &src[0..6] == b"GIF89a") {
        decode_gif_to_gs_rgba(src, dst)
    } else if src.len() >= 6 && src[0] == 0 && src[1] == 0 && src[2] == 1 && src[3] == 0 {
        decode_ico_to_gs_rgba(src, dst)
    } else if src.len() >= 2 && src[0] == b'B' && src[1] == b'M' {
        decode_bmp_to_gs_rgba(src, dst)
    } else if src.len() >= 18 && matches!(src[2], 2 | 10) && matches!(src[16], 24 | 32) {
        decode_tga_to_gs_rgba(src, dst)
    } else {
        Err(ImageDecodeError::UnsupportedFormat)
    }
}

#[inline]
fn extract_masked_u8(px: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max_val = mask >> shift;
    if max_val == 0 {
        return 0;
    }
    let val = (px & mask) >> shift;
    if max_val == 255 {
        val as u8
    } else {
        ((u64::from(val) * 255 + u64::from(max_val / 2)) / u64::from(max_val)) as u8
    }
}

/// Decodes a 24-bit BGR or 32-bit BGRA/BI_BITFIELDS BMP image (bottom-up or top-down) into GS `PSMCT32` RGBA.
pub fn decode_bmp_to_gs_rgba(
    src: &[u8],
    dst: &mut [u8],
) -> Result<DecodedImageMeta, ImageDecodeError> {
    if src.len() < 54 || src[0] != b'B' || src[1] != b'M' {
        return Err(ImageDecodeError::InvalidHeader);
    }
    let dib_size = u32::from_le_bytes([src[14], src[15], src[16], src[17]]);
    if dib_size < 40 {
        return Err(ImageDecodeError::InvalidHeader);
    }
    let pixel_offset = u32::from_le_bytes([src[10], src[11], src[12], src[13]]) as usize;
    let width_i = i32::from_le_bytes([src[18], src[19], src[20], src[21]]);
    let height_i = i32::from_le_bytes([src[22], src[23], src[24], src[25]]);
    let bpp = u16::from_le_bytes([src[28], src[29]]);
    let compression = u32::from_le_bytes([src[30], src[31], src[32], src[33]]);

    if width_i <= 0 || height_i == 0 || width_i > 1024 || height_i.unsigned_abs() > 1024 {
        return Err(ImageDecodeError::InvalidHeader);
    }
    if compression != 0 && compression != 3 {
        return Err(ImageDecodeError::UnsupportedFormat);
    }
    if bpp != 24 && bpp != 32 {
        return Err(ImageDecodeError::UnsupportedBpp);
    }

    let (r_mask, g_mask, b_mask, a_mask) = if compression == 3 && bpp == 32 {
        if src.len() < 66 {
            return Err(ImageDecodeError::InvalidHeader);
        }
        let rm = u32::from_le_bytes([src[54], src[55], src[56], src[57]]);
        let gm = u32::from_le_bytes([src[58], src[59], src[60], src[61]]);
        let bm = u32::from_le_bytes([src[62], src[63], src[64], src[65]]);
        let am = if dib_size >= 56 && src.len() >= 70 {
            u32::from_le_bytes([src[66], src[67], src[68], src[69]])
        } else {
            0
        };
        (rm, gm, bm, am)
    } else {
        (0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000)
    };

    let w = width_i as usize;
    let h = height_i.unsigned_abs() as usize;
    let top_down = height_i < 0;
    let byte_len = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(4))
        .ok_or(ImageDecodeError::InvalidHeader)?;
    if dst.len() < byte_len {
        return Err(ImageDecodeError::BufferTooSmall);
    }

    let bytes_per_px = (bpp / 8) as usize;
    let row_stride = (w * bytes_per_px + 3) & !3;
    let total_src = row_stride
        .checked_mul(h)
        .and_then(|n| pixel_offset.checked_add(n))
        .ok_or(ImageDecodeError::InvalidHeader)?;
    if total_src > src.len() {
        return Err(ImageDecodeError::InvalidHeader);
    }

    for y in 0..h {
        let src_row = if top_down { y } else { h - 1 - y };
        let row_start = pixel_offset + src_row * row_stride;
        let dst_row = y * w * 4;
        for x in 0..w {
            let sp = row_start + x * bytes_per_px;
            let dp = dst_row + x * 4;
            if bytes_per_px == 4 && compression == 3 {
                let raw_px = u32::from_le_bytes([src[sp], src[sp + 1], src[sp + 2], src[sp + 3]]);
                dst[dp] = extract_masked_u8(raw_px, r_mask);
                dst[dp + 1] = extract_masked_u8(raw_px, g_mask);
                dst[dp + 2] = extract_masked_u8(raw_px, b_mask);
                dst[dp + 3] = if a_mask != 0 {
                    srgb_alpha_to_gs(extract_masked_u8(raw_px, a_mask))
                } else {
                    0x80
                };
            } else {
                dst[dp] = src[sp + 2];
                dst[dp + 1] = src[sp + 1];
                dst[dp + 2] = src[sp];
                dst[dp + 3] = if bytes_per_px == 4 {
                    srgb_alpha_to_gs(src[sp + 3])
                } else {
                    0x80
                };
            }
        }
    }

    Ok(DecodedImageMeta {
        width: w as u16,
        height: h as u16,
        byte_len,
    })
}

/// Decodes an uncompressed (`type=2`) or RLE (`type=10`) 24/32-bit TGA into GS `PSMCT32` RGBA.
pub fn decode_tga_to_gs_rgba(
    src: &[u8],
    dst: &mut [u8],
) -> Result<DecodedImageMeta, ImageDecodeError> {
    if src.len() < 18 {
        return Err(ImageDecodeError::InvalidHeader);
    }
    let id_len = src[0] as usize;
    let color_map_type = src[1];
    let img_type = src[2];
    let w = u16::from_le_bytes([src[12], src[13]]) as usize;
    let h = u16::from_le_bytes([src[14], src[15]]) as usize;
    let bpp = src[16];
    let desc = src[17];

    if color_map_type != 0 || !matches!(img_type, 2 | 10) || w == 0 || h == 0 || w > 1024 || h > 1024 {
        return Err(ImageDecodeError::InvalidHeader);
    }
    if bpp != 24 && bpp != 32 {
        return Err(ImageDecodeError::UnsupportedBpp);
    }

    let byte_len = w * h * 4;
    if dst.len() < byte_len {
        return Err(ImageDecodeError::BufferTooSmall);
    }

    let bytes_per_px = (bpp / 8) as usize;
    let top_origin = (desc & 0x20) != 0;
    let right_origin = (desc & 0x10) != 0;
    let mut pos = 18 + id_len;
    if pos > src.len() {
        return Err(ImageDecodeError::InvalidHeader);
    }

    let total_px = w * h;
    let write_px = |dst: &mut [u8], idx: usize, px: [u8; 4]| {
        let row = idx / w;
        let col = idx % w;
        let out_y = if top_origin { row } else { h - 1 - row };
        let out_x = if right_origin { w - 1 - col } else { col };
        let dp = (out_y * w + out_x) * 4;
        dst[dp..dp + 4].copy_from_slice(&px);
    };

    let read_px = |buf: &[u8], p: usize| -> Result<[u8; 4], ImageDecodeError> {
        if p + bytes_per_px > buf.len() {
            return Err(ImageDecodeError::InvalidHeader);
        }
        let a = if bytes_per_px == 4 {
            srgb_alpha_to_gs(buf[p + 3])
        } else {
            0x80
        };
        Ok([buf[p + 2], buf[p + 1], buf[p], a])
    };

    if img_type == 2 {
        for i in 0..total_px {
            let px = read_px(src, pos)?;
            pos += bytes_per_px;
            write_px(dst, i, px);
        }
    } else {
        let mut i = 0usize;
        while i < total_px {
            if pos >= src.len() {
                return Err(ImageDecodeError::InvalidHeader);
            }
            let hdr = src[pos];
            pos += 1;
            let count = ((hdr & 0x7F) as usize) + 1;
            if (hdr & 0x80) != 0 {
                let px = read_px(src, pos)?;
                pos += bytes_per_px;
                for _ in 0..count {
                    if i >= total_px {
                        break;
                    }
                    write_px(dst, i, px);
                    i += 1;
                }
            } else {
                for _ in 0..count {
                    if i >= total_px {
                        break;
                    }
                    let px = read_px(src, pos)?;
                    pos += bytes_per_px;
                    write_px(dst, i, px);
                    i += 1;
                }
            }
        }
    }

    Ok(DecodedImageMeta {
        width: w as u16,
        height: h as u16,
        byte_len,
    })
}
