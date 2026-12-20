//! PlayStation 2 GS `PSMT8` -> `PSMCT32` VRAM texture swizzling & inverse unswizzling
//! (Victor Suba / `ps2sdk` GS page/block interleaving algorithm).

/// Returns `log2(n)` for power-of-two texture dimensions in `[1, 1024]` (`TEX0.TW` / `TH`).
#[inline]
pub const fn log2_pow2(dim: u16) -> Option<u8> {
    if dim == 0 || (dim & (dim - 1)) != 0 || dim > 1024 {
        return None;
    }
    Some(dim.trailing_zeros() as u8)
}

/// Swizzles a linear 8-bit (`PSMT8`) texture into GS `PSMCT32` block layout for high-speed DMA Path 3 upload.
/// Requires `width` and `height` to be multiples of 16 and `src.len() == dst.len() == width * height`.
pub fn swizzle_psmt8_to_psmct32(src: &[u8], dst: &mut [u8], width: usize, height: usize) -> bool {
    let expected = width.saturating_mul(height);
    if width == 0
        || height == 0
        || (width & 0xF) != 0
        || (height & 0xF) != 0
        || src.len() != expected
        || dst.len() != expected
    {
        return false;
    }

    let stride2 = width * 2;
    let mut y = 0;
    while y < height {
        let block_y = (y & !0xF) * width;
        let swap_selector = (((y + 2) >> 2) & 0x1) * 4;
        let pos_y = (((y & !3) >> 1) + (y & 1)) & 0x7;
        let row_base = block_y + pos_y * stride2 + ((y >> 1) & 1);
        let src_row = &src[y * width..y * width + width];
        let mut x = 0;
        while x < width {
            let dst_idx = row_base
                + (x & !0xF) * 2
                + (((x + swap_selector) & 0x7) * 4)
                + ((x >> 2) & 2);
            dst[dst_idx] = src_row[x];
            x += 1;
        }
        y += 1;
    }
    true
}

/// Inverse of `swizzle_psmt8_to_psmct32`, useful for verification and studio preview decoding.
pub fn unswizzle_psmct32_to_psmt8(src: &[u8], dst: &mut [u8], width: usize, height: usize) -> bool {
    let expected = width.saturating_mul(height);
    if width == 0
        || height == 0
        || (width & 0xF) != 0
        || (height & 0xF) != 0
        || src.len() != expected
        || dst.len() != expected
    {
        return false;
    }

    let stride2 = width * 2;
    let mut y = 0;
    while y < height {
        let block_y = (y & !0xF) * width;
        let swap_selector = (((y + 2) >> 2) & 0x1) * 4;
        let pos_y = (((y & !3) >> 1) + (y & 1)) & 0x7;
        let row_base = block_y + pos_y * stride2 + ((y >> 1) & 1);
        let dst_row = &mut dst[y * width..y * width + width];
        let mut x = 0;
        while x < width {
            let src_idx = row_base
                + (x & !0xF) * 2
                + (((x + swap_selector) & 0x7) * 4)
                + ((x >> 2) & 2);
            dst_row[x] = src[src_idx];
            x += 1;
        }
        y += 1;
    }
    true
}
