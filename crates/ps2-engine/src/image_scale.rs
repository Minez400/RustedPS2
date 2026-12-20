//! Zero-allocation `#![no_std]` GS `PSMCT32` RGBA aspect-fit and box-average downscaler.
//!
//! Designed for streaming decoded web/disk images (`PNG`, `JPEG`, `BMP`, `TGA`) into
//! fixed-size PlayStation 2 GS VRAM texture slots (`128x128`, `256x256`, etc.).

/// Returns `true` if `bytes` begins with a recognized `PNG`, `JPEG`, `GIF`, `ICO`, `BMP`, or `TGA` header.
#[inline]
pub fn looks_like_image_bytes(bytes: &[u8]) -> bool {
    if bytes.len() >= 8 && bytes[0..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return true;
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return true;
    }
    if bytes.len() >= 6 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a") {
        return true;
    }
    if bytes.len() >= 6 && bytes[0] == 0 && bytes[1] == 0 && bytes[2] == 1 && bytes[3] == 0 {
        let count = u16::from_le_bytes([bytes[4], bytes[5]]);
        return count > 0;
    }
    if bytes.len() >= 2 && bytes[0] == b'B' && bytes[1] == b'M' {
        return true;
    }
    if bytes.len() >= 18
        && bytes[1] == 0
        && matches!(bytes[2], 2 | 10)
        && matches!(bytes[16], 24 | 32)
    {
        let w = u16::from_le_bytes([bytes[12], bytes[13]]);
        let h = u16::from_le_bytes([bytes[14], bytes[15]]);
        return w > 0 && h > 0 && w <= 1024 && h <= 1024;
    }
    false
}

/// Computes `(fit_w, fit_h)` inside `(max_w, max_h)` preserving aspect ratio without upscaling.
#[inline]
pub const fn fit_dimensions(src_w: u16, src_h: u16, max_w: u16, max_h: u16) -> (u16, u16) {
    if src_w == 0 || src_h == 0 || max_w == 0 || max_h == 0 {
        return (0, 0);
    }
    if src_w <= max_w && src_h <= max_h {
        return (src_w, src_h);
    }
    let sw = src_w as u32;
    let sh = src_h as u32;
    let mw = max_w as u32;
    let mh = max_h as u32;
    if sw * mh >= mw * sh {
        let mut h = (sh * mw + sw / 2) / sw;
        if h == 0 {
            h = 1;
        }
        if h > mh {
            h = mh;
        }
        (max_w, h as u16)
    } else {
        let mut w = (sw * mh + sh / 2) / sh;
        if w == 0 {
            w = 1;
        }
        if w > mw {
            w = mw;
        }
        (w as u16, max_h)
    }
}

/// Copies or area-averages `src` (`src_w * src_h * 4` GS RGBA bytes) into the top-left
/// `dst_w * dst_h` region of a `dst_stride_px`-wide destination texture buffer.
///
/// Clears one guard texel column/row past `(dst_w, dst_h)` when smaller than `dst_stride_px`
/// / `dst` height so GS `CLAMP` sampling never bleeds stale pixels from earlier uploads.
pub fn downsample_rgba_into_stride(
    src: &[u8],
    src_w: u16,
    src_h: u16,
    dst_w: u16,
    dst_h: u16,
    dst_stride_px: u16,
    dst: &mut [u8],
) {
    let sw = usize::from(src_w);
    let sh = usize::from(src_h);
    let dw = usize::from(dst_w);
    let dh = usize::from(dst_h);
    let stride = usize::from(dst_stride_px);
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || dw > stride {
        return;
    }
    let Some(src_need) = sw.checked_mul(sh).and_then(|n| n.checked_mul(4)) else {
        return;
    };
    let Some(dst_need) = stride.checked_mul(dh).and_then(|n| n.checked_mul(4)) else {
        return;
    };
    if src.len() < src_need || dst.len() < dst_need {
        return;
    }

    if dw == sw && dh == sh {
        let row_bytes = dw * 4;
        for y in 0..dh {
            let s_off = y * row_bytes;
            let d_off = y * stride * 4;
            dst[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
        }
    } else {
        for dy in 0..dh {
            let sy0 = (dy * sh) / dh;
            let sy1 = (((dy + 1) * sh) / dh).max(sy0 + 1).min(sh);
            let dst_row = dy * stride * 4;
            for dx in 0..dw {
                let sx0 = (dx * sw) / dw;
                let sx1 = (((dx + 1) * sw) / dw).max(sx0 + 1).min(sw);
                let mut sr = 0u32;
                let mut sg = 0u32;
                let mut sb = 0u32;
                let mut sa = 0u32;
                for sy in sy0..sy1 {
                    let row_base = sy * sw * 4;
                    for sx in sx0..sx1 {
                        let sp = row_base + sx * 4;
                        sr += u32::from(src[sp]);
                        sg += u32::from(src[sp + 1]);
                        sb += u32::from(src[sp + 2]);
                        sa += u32::from(src[sp + 3]);
                    }
                }
                let cnt = ((sx1 - sx0) * (sy1 - sy0)) as u32;
                let half = cnt >> 1;
                let dp = dst_row + dx * 4;
                dst[dp] = ((sr + half) / cnt) as u8;
                dst[dp + 1] = ((sg + half) / cnt) as u8;
                dst[dp + 2] = ((sb + half) / cnt) as u8;
                dst[dp + 3] = ((sa + half) / cnt) as u8;
            }
        }
    }

    // Clamp-edge hygiene: duplicate last column/row by 1 texel if room exists to avoid stale bleed.
    if dw < stride {
        for dy in 0..dh {
            let last = (dy * stride + (dw - 1)) * 4;
            let guard = last + 4;
            dst.copy_within(last..last + 4, guard);
        }
    }
    let next_row_start = dh * stride * 4;
    let guard_w = (dw + 1).min(stride) * 4;
    if next_row_start + guard_w <= dst.len() {
        let prev_row_start = (dh - 1) * stride * 4;
        dst.copy_within(prev_row_start..prev_row_start + guard_w, next_row_start);
    }
}

/// Packs GS `PSMCT32` RGBA (`[R, G, B, a_gs]`) into GS `PSMCT16` (RGBA5551 little-endian `u16`:
/// `R[4:0] | G[9:5] | B[14:10] | A[15]`) using 4x4 ordered Bayer dithering.
///
/// Both `src_rgba` and `dst_u16` use row width `stride_px`, copying the active `w x h` region
/// and duplicating one clamp-edge guard column/row if room exists.
pub fn pack_rgba_to_psmct16_dithered(
    src_rgba: &[u8],
    w: u16,
    h: u16,
    stride_px: u16,
    dst_u16: &mut [u8],
) {
    const BAYER_4X4: [[u16; 4]; 4] = [
        [0, 4, 1, 5],
        [6, 2, 7, 3],
        [1, 5, 0, 4],
        [7, 3, 6, 2],
    ];

    let dw = usize::from(w);
    let dh = usize::from(h);
    let stride = usize::from(stride_px);
    if dw == 0 || dh == 0 || dw > stride {
        return;
    }
    let Some(src_need) = stride.checked_mul(dh).and_then(|n| n.checked_mul(4)) else {
        return;
    };
    let Some(dst_need) = stride.checked_mul(dh).and_then(|n| n.checked_mul(2)) else {
        return;
    };
    if src_rgba.len() < src_need || dst_u16.len() < dst_need {
        return;
    }

    for y in 0..dh {
        let b_row = &BAYER_4X4[y & 3];
        let s_row = y * stride * 4;
        let d_row = y * stride * 2;
        for x in 0..dw {
            let sp = s_row + x * 4;
            let d = b_row[x & 3];
            let r5 = (u16::from(src_rgba[sp]) + d).min(255) >> 3;
            let g5 = (u16::from(src_rgba[sp + 1]) + d).min(255) >> 3;
            let b5 = (u16::from(src_rgba[sp + 2]) + d).min(255) >> 3;
            let a1 = if src_rgba[sp + 3] >= 0x40 { 1u16 } else { 0u16 };
            let packed = r5 | (g5 << 5) | (b5 << 10) | (a1 << 15);
            let dp = d_row + x * 2;
            let le = packed.to_le_bytes();
            dst_u16[dp] = le[0];
            dst_u16[dp + 1] = le[1];
        }
        if dw < stride {
            let last = d_row + (dw - 1) * 2;
            dst_u16.copy_within(last..last + 2, last + 2);
        }
    }

    let next_row = dh * stride * 2;
    let guard_w = (dw + 1).min(stride) * 2;
    if next_row + guard_w <= dst_u16.len() {
        let prev_row = (dh - 1) * stride * 2;
        dst_u16.copy_within(prev_row..prev_row + guard_w, next_row);
    }
}
