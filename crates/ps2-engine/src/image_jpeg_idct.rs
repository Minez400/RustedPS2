//! Fixed-point 2D JPEG IDCT (`8x8`, `4x4`, `2x2`, `1x1`), YCbCr-to-GS RGBA conversion,
//! and division-free scaled MCU writer.

/// Computes `scale_shift` (`0..=3`, representing 1/1, 1/2, 1/4, 1/8) so `(w, h)` fits in `max_dim`.
#[inline]
pub(crate) const fn choose_scale_shift(w: usize, h: usize, max_dim: usize) -> u8 {
    let mut s = 0u8;
    while s < 3 && (w.div_ceil(1usize << s) > max_dim || h.div_ceil(1usize << s) > max_dim) {
        s += 1;
    }
    s
}

/// Fixed-point 2D IDCT supporting `8x8` (`scale_shift=0`), `4x4` (`1`), `2x2` (`2`), and `1x1` (`3`).
/// Writes `(8 >> scale_shift) x (8 >> scale_shift)` samples in row-major order into `out`.
pub(crate) fn idct_scaled(coeffs: &[i32; 64], scale_shift: u8, out: &mut [u8; 64]) {
    match scale_shift {
        0 => idct_8x8(coeffs, out),
        1 => idct_4x4(coeffs, out),
        2 => idct_2x2(coeffs, out),
        _ => {
            let v = ((coeffs[0] + 4) >> 3) + 128;
            out[0] = v.clamp(0, 255) as u8;
        }
    }
}

fn idct_8x8(coeffs: &[i32; 64], out: &mut [u8; 64]) {
    const COS8: [[i32; 8]; 8] = [
        [1024, 1420, 1338, 1204, 1024, 804, 554, 283],
        [1024, 1204, 554, -283, -1024, -1420, -1338, -804],
        [1024, 804, -554, -1420, -1024, 283, 1338, 1204],
        [1024, 283, -1338, -804, 1024, 1204, -554, -1420],
        [1024, -283, -1338, 804, 1024, -1204, -554, 1420],
        [1024, -804, -554, 1420, -1024, -283, 1338, -1204],
        [1024, -1204, 554, 283, -1024, 1420, -1338, 804],
        [1024, -1420, 1338, -1204, 1024, -804, 554, -283],
    ];
    let mut tmp = [0i32; 64];
    for r in 0..8 {
        let base = r * 8;
        let c = &coeffs[base..base + 8];
        if (c[1] | c[2] | c[3] | c[4] | c[5] | c[6] | c[7]) == 0 {
            tmp[base..base + 8].fill(c[0]);
            continue;
        }
        for x in 0..8 {
            let row = &COS8[x];
            let s = c[0] * row[0]
                + c[1] * row[1]
                + c[2] * row[2]
                + c[3] * row[3]
                + c[4] * row[4]
                + c[5] * row[5]
                + c[6] * row[6]
                + c[7] * row[7];
            tmp[base + x] = s >> 10;
        }
    }
    for x in 0..8 {
        let t0 = tmp[x];
        let t1 = tmp[8 + x];
        let t2 = tmp[16 + x];
        let t3 = tmp[24 + x];
        let t4 = tmp[32 + x];
        let t5 = tmp[40 + x];
        let t6 = tmp[48 + x];
        let t7 = tmp[56 + x];
        if (t1 | t2 | t3 | t4 | t5 | t6 | t7) == 0 {
            let v = (((t0 << 10) + (1 << 12)) >> 13) + 128;
            let px = v.clamp(0, 255) as u8;
            for y in 0..8 {
                out[y * 8 + x] = px;
            }
            continue;
        }
        for y in 0..8 {
            let row = &COS8[y];
            let s = t0 * row[0]
                + t1 * row[1]
                + t2 * row[2]
                + t3 * row[3]
                + t4 * row[4]
                + t5 * row[5]
                + t6 * row[6]
                + t7 * row[7];
            let v = ((s + (1 << 12)) >> 13) + 128;
            out[y * 8 + x] = v.clamp(0, 255) as u8;
        }
    }
}

fn idct_4x4(coeffs: &[i32; 64], out: &mut [u8; 64]) {
    const COS4: [[i32; 4]; 4] = [
        [1024, 1338, 1024, 554],
        [1024, 554, -1024, -1338],
        [1024, -554, -1024, 1338],
        [1024, -1338, 1024, -554],
    ];
    let mut tmp = [0i32; 16];
    for r in 0..4 {
        let base = r * 8;
        let c = &coeffs[base..base + 4];
        for x in 0..4 {
            let row = &COS4[x];
            let s = c[0] * row[0] + c[1] * row[1] + c[2] * row[2] + c[3] * row[3];
            tmp[r * 4 + x] = s >> 10;
        }
    }
    for x in 0..4 {
        for y in 0..4 {
            let row = &COS4[y];
            let s = tmp[x] * row[0]
                + tmp[4 + x] * row[1]
                + tmp[8 + x] * row[2]
                + tmp[12 + x] * row[3];
            let v = ((s + (1 << 12)) >> 13) + 128;
            out[y * 4 + x] = v.clamp(0, 255) as u8;
        }
    }
}

fn idct_2x2(coeffs: &[i32; 64], out: &mut [u8; 64]) {
    let mut tmp = [0i32; 4];
    for r in 0..2 {
        let base = r * 8;
        let c0 = coeffs[base];
        let c1 = coeffs[base + 1];
        tmp[r * 2] = c0 + c1;
        tmp[r * 2 + 1] = c0 - c1;
    }
    for x in 0..2 {
        let t0 = tmp[x];
        let t1 = tmp[2 + x];
        let v0 = (((t0 + t1) + 4) >> 3) + 128;
        let v1 = (((t0 - t1) + 4) >> 3) + 128;
        out[x] = v0.clamp(0, 255) as u8;
        out[2 + x] = v1.clamp(0, 255) as u8;
    }
}

#[inline]
pub(crate) fn ycbcr_to_rgb(y: u8, cb: u8, cr: u8) -> [u8; 4] {
    let yi = i32::from(y);
    let cbi = i32::from(cb) - 128;
    let cri = i32::from(cr) - 128;
    let r = yi + ((359 * cri + 128) >> 8);
    let g = yi - ((88 * cbi + 183 * cri + 128) >> 8);
    let b = yi + ((454 * cbi + 128) >> 8);
    [
        r.clamp(0, 255) as u8,
        g.clamp(0, 255) as u8,
        b.clamp(0, 255) as u8,
        0x80,
    ]
}

/// Writes one decoded MCU (`y_blocks`, `cb_block`, `cr_block`) at `scale_shift` into GS `PSMCT32` `dst`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_mcu_scaled(
    dst: &mut [u8],
    out_w: usize,
    out_h: usize,
    mx: usize,
    my: usize,
    h0: usize,
    v0: usize,
    num_comps: usize,
    scale_shift: u8,
    y_blocks: &[[u8; 64]; 4],
    cb_block: &[u8; 64],
    cr_block: &[u8; 64],
) {
    let blk_shift = 3usize.saturating_sub(usize::from(scale_shift));
    let blk_dim = 1usize << blk_shift;
    let blk_mask = blk_dim - 1;
    let mcu_w = h0 * blk_dim;
    let mcu_h = v0 * blk_dim;
    let base_x = mx * mcu_w;
    let base_y = my * mcu_h;

    for py in 0..mcu_h {
        let oy = base_y + py;
        if oy >= out_h {
            break;
        }
        let by = (py >> blk_shift).min(v0 - 1);
        let ly = py & blk_mask;
        let cy = if v0 == 2 { py >> 1 } else { py };
        let row_dst = oy * out_w;
        for px in 0..mcu_w {
            let ox = base_x + px;
            if ox >= out_w {
                break;
            }
            let bx = (px >> blk_shift).min(h0 - 1);
            let lx = px & blk_mask;
            let yv = y_blocks[by * h0 + bx][(ly << blk_shift) + lx];
            let dp = (row_dst + ox) * 4;
            if num_comps == 1 {
                dst[dp] = yv;
                dst[dp + 1] = yv;
                dst[dp + 2] = yv;
                dst[dp + 3] = 0x80;
            } else {
                let cx = if h0 == 2 { px >> 1 } else { px };
                let ci = (cy << blk_shift) + cx;
                let rgba = ycbcr_to_rgb(yv, cb_block[ci], cr_block[ci]);
                dst[dp..dp + 4].copy_from_slice(&rgba);
            }
        }
    }
}
