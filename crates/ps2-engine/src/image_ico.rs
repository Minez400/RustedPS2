//! Zero-allocation `#![no_std]` runtime ICO (`00 00 01 00`) decoder -> GS `PSMCT32` RGBA.
//! Supports both PNG-embedded icons and DIB/BMP icons (32/24/8/4/1-bit with AND transparency mask).

use crate::image_decode::{srgb_alpha_to_gs, DecodedImageMeta, ImageDecodeError};
use crate::image_png::decode_png_to_gs_rgba;

const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Decodes the highest-resolution valid icon inside an `.ico` container into GS `PSMCT32` RGBA.
pub fn decode_ico_to_gs_rgba(
    src: &[u8],
    dst: &mut [u8],
) -> Result<DecodedImageMeta, ImageDecodeError> {
    if src.len() < 6 || src[0] != 0 || src[1] != 0 || src[2] != 1 || src[3] != 0 {
        return Err(ImageDecodeError::InvalidHeader);
    }
    let count = u16::from_le_bytes([src[4], src[5]]) as usize;
    if count == 0 || 6 + count * 16 > src.len() {
        return Err(ImageDecodeError::InvalidHeader);
    }

    // Collect valid candidates (up to 16) sorted by descending resolution/depth, falling back cleanly
    // if the highest-resolution entry exceeds `dst` or uses an unsupported format.
    let mut cands = [(0usize, 0usize, 0u32); 16];
    let mut cand_count = 0usize;
    for i in 0..count {
        let e = 6 + i * 16;
        let w = if src[e] == 0 { 256usize } else { usize::from(src[e]) };
        let h = if src[e + 1] == 0 { 256usize } else { usize::from(src[e + 1]) };
        let bpp = u16::from_le_bytes([src[e + 6], src[e + 7]]) as u32;
        let size = u32::from_le_bytes([src[e + 8], src[e + 9], src[e + 10], src[e + 11]]) as usize;
        let off = u32::from_le_bytes([src[e + 12], src[e + 13], src[e + 14], src[e + 15]]) as usize;
        let Some(end) = off.checked_add(size) else {
            continue;
        };
        if size == 0 || end > src.len() {
            continue;
        }
        let score = (w.max(h) as u32) * 64 + bpp.min(32);
        if cand_count < cands.len() {
            cands[cand_count] = (off, end, score);
            cand_count += 1;
        } else if let Some((min_idx, &(_, _, min_s))) =
            cands.iter().enumerate().min_by_key(|(_, (_, _, s))| *s)
        {
            if score > min_s {
                cands[min_idx] = (off, end, score);
            }
        }
    }
    if cand_count == 0 {
        return Err(ImageDecodeError::InvalidHeader);
    }
    cands[..cand_count].sort_unstable_by_key(|a| core::cmp::Reverse(a.2));

    let mut last_err = ImageDecodeError::InvalidHeader;
    for &(off, end, _) in &cands[..cand_count] {
        let entry = &src[off..end];
        let res = if entry.len() >= 8 && entry[0..8] == PNG_SIG {
            decode_png_to_gs_rgba(entry, dst)
        } else {
            decode_ico_dib(entry, dst)
        };
        match res {
            Ok(meta) => return Ok(meta),
            Err(err) => last_err = err,
        }
    }
    Err(last_err)
}

fn decode_ico_dib(dib: &[u8], dst: &mut [u8]) -> Result<DecodedImageMeta, ImageDecodeError> {
    if dib.len() < 40 {
        return Err(ImageDecodeError::InvalidHeader);
    }
    let hdr_size = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]) as usize;
    if hdr_size < 40 || hdr_size > dib.len() {
        return Err(ImageDecodeError::InvalidHeader);
    }
    let w = i32::from_le_bytes([dib[4], dib[5], dib[6], dib[7]]);
    let h_dbl = i32::from_le_bytes([dib[8], dib[9], dib[10], dib[11]]);
    let bpp = u16::from_le_bytes([dib[14], dib[15]]);
    let comp = u32::from_le_bytes([dib[16], dib[17], dib[18], dib[19]]);
    let colors_used = u32::from_le_bytes([dib[32], dib[33], dib[34], dib[35]]) as usize;

    if w <= 0 || h_dbl <= 0 || comp != 0 {
        return Err(ImageDecodeError::UnsupportedFormat);
    }
    // Validate `bpp` BEFORE using `1usize << bpp` or computing row stride.
    if !matches!(bpp, 1 | 4 | 8 | 24 | 32) {
        return Err(ImageDecodeError::UnsupportedBpp);
    }
    let width = w as usize;
    let height = (h_dbl / 2) as usize;
    if width == 0 || height == 0 || width > 256 || height > 256 {
        return Err(ImageDecodeError::InvalidHeader);
    }
    let byte_len = width * height * 4;
    if dst.len() < byte_len {
        return Err(ImageDecodeError::BufferTooSmall);
    }

    let pal_entries = if bpp <= 8 {
        if colors_used > 0 {
            colors_used.min(256)
        } else {
            1usize << bpp
        }
    } else {
        0
    };
    let pal_off = hdr_size;
    let xor_off = pal_off + pal_entries * 4;
    let xor_stride = (width * usize::from(bpp)).div_ceil(32) * 4;
    let and_off = xor_off + xor_stride * height;
    let and_stride = width.div_ceil(32) * 4;
    if and_off > dib.len() {
        return Err(ImageDecodeError::InvalidHeader);
    }
    let has_and = and_off + and_stride * height <= dib.len();

    for y in 0..height {
        let src_y = height - 1 - y;
        let row_off = xor_off + src_y * xor_stride;
        let and_row = and_off + src_y * and_stride;
        for x in 0..width {
            let masked = has_and && ((dib[and_row + (x >> 3)] >> (7 - (x & 7))) & 1) != 0;
            let px = match bpp {
                32 => {
                    let sp = row_off + x * 4;
                    [dib[sp + 2], dib[sp + 1], dib[sp], srgb_alpha_to_gs(dib[sp + 3])]
                }
                24 => {
                    let sp = row_off + x * 3;
                    let a = if masked { 0 } else { 0x80 };
                    [dib[sp + 2], dib[sp + 1], dib[sp], a]
                }
                8 | 4 | 1 => {
                    let idx = match bpp {
                        8 => usize::from(dib[row_off + x]),
                        4 => {
                            let b = dib[row_off + (x >> 1)];
                            usize::from(if (x & 1) == 0 { b >> 4 } else { b & 0x0F })
                        }
                        _ => usize::from((dib[row_off + (x >> 3)] >> (7 - (x & 7))) & 1),
                    };
                    if idx < pal_entries {
                        let po = pal_off + idx * 4;
                        let a = if masked { 0 } else { 0x80 };
                        [dib[po + 2], dib[po + 1], dib[po], a]
                    } else {
                        [0, 0, 0, 0]
                    }
                }
                _ => return Err(ImageDecodeError::UnsupportedBpp),
            };
            let dp = (y * width + x) * 4;
            dst[dp..dp + 4].copy_from_slice(&px);
        }
    }

    Ok(DecodedImageMeta {
        width: width as u16,
        height: height as u16,
        byte_len,
    })
}
