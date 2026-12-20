//! Zero-allocation `#![no_std]` Progressive DCT JPEG (`SOF2`, ITU-T T.81 §G.1.2) decoder
//! with scaled IDCT downscaling and automatic DC-only fallback for oversized (>1024px) photos.

use crate::image_decode::{DecodedImageMeta, ImageDecodeError};
use crate::image_jpeg_core::{
    choose_scale_shift, extend_sign, idct_scaled, parse_dht, parse_dqt, write_mcu_scaled,
    Component, JpegBitReader, JpegHuffTable, ZIGZAG,
};

pub(crate) struct ProgFrame<'a> {
    pub src: &'a [u8],
    pub pos: usize,
    pub width: usize,
    pub height: usize,
    pub num_comps: usize,
    pub max_h: usize,
    pub max_v: usize,
    pub restart_interval: usize,
    pub qtables: &'a mut [[u16; 64]; 4],
    pub dc_tables: &'a mut [JpegHuffTable; 4],
    pub ac_tables: &'a mut [JpegHuffTable; 4],
    pub comps: &'a mut [Component; 3],
}

/// Decodes all progressive (`SOF2`) scans from `frame.pos` until `EOI` into GS `PSMCT32` `dst`.
pub(crate) fn decode_progressive_jpeg(
    frame: &mut ProgFrame<'_>,
    max_dim: usize,
    coeff_scratch: &mut [i16],
    dst: &mut [u8],
) -> Result<DecodedImageMeta, ImageDecodeError> {
    let mcu_cols = frame.width.div_ceil(frame.max_h * 8);
    let mcu_rows = frame.height.div_ceil(frame.max_v * 8);

    // Block geometry per component (in MCU-aligned strides so interleaved/non-interleaved scans match).
    let mut comp_bw = [0usize; 3];
    let mut comp_bh = [0usize; 3];
    let mut comp_base_blk = [0usize; 3];
    let mut total_blocks = 0usize;
    for c in 0..frame.num_comps {
        let bw = mcu_cols * usize::from(frame.comps[c].h_samp);
        let bh = mcu_rows * usize::from(frame.comps[c].v_samp);
        comp_bw[c] = bw;
        comp_bh[c] = bh;
        comp_base_blk[c] = total_blocks;
        total_blocks = total_blocks
            .checked_add(bw.checked_mul(bh).ok_or(ImageDecodeError::InvalidHeader)?)
            .ok_or(ImageDecodeError::InvalidHeader)?;
    }

    let mut scale_shift = choose_scale_shift(frame.width, frame.height, max_dim);
    let full_need = total_blocks.checked_mul(64);
    let dc_only = match full_need {
        Some(n) if n <= coeff_scratch.len() && scale_shift < 3 => false,
        _ => {
            if total_blocks > coeff_scratch.len() {
                return Err(ImageDecodeError::BufferTooSmall);
            }
            scale_shift = 3;
            true
        }
    };

    let out_w = frame.width.div_ceil(1usize << scale_shift);
    let out_h = frame.height.div_ceil(1usize << scale_shift);
    let byte_len = out_w
        .checked_mul(out_h)
        .and_then(|n| n.checked_mul(4))
        .ok_or(ImageDecodeError::InvalidHeader)?;
    if dst.len() < byte_len {
        return Err(ImageDecodeError::BufferTooSmall);
    }

    let stride_coeffs = if dc_only { 1usize } else { 64usize };
    coeff_scratch[..total_blocks * stride_coeffs].fill(0);

    let mut scans_decoded = 0usize;
    let src = frame.src;
    while frame.pos + 1 < src.len() {
        while frame.pos < src.len() && src[frame.pos] != 0xFF {
            frame.pos += 1;
        }
        while frame.pos < src.len() && src[frame.pos] == 0xFF {
            frame.pos += 1;
        }
        if frame.pos >= src.len() {
            break;
        }
        let marker = src[frame.pos];
        frame.pos += 1;
        if marker == 0xD9 {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if frame.pos + 2 > src.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([src[frame.pos], src[frame.pos + 1]]) as usize;
        if seg_len < 2 || frame.pos + seg_len > src.len() {
            return Err(ImageDecodeError::InvalidHeader);
        }
        let seg = &src[frame.pos + 2..frame.pos + seg_len];
        frame.pos += seg_len;

        match marker {
            0xDB => parse_dqt(seg, frame.qtables)?,
            0xC4 => parse_dht(seg, frame.dc_tables, frame.ac_tables)?,
            0xDD => {
                if seg.len() < 2 {
                    return Err(ImageDecodeError::InvalidHeader);
                }
                frame.restart_interval = u16::from_be_bytes([seg[0], seg[1]]) as usize;
            }
            0xDA => {
                if seg.is_empty() {
                    return Err(ImageDecodeError::InvalidHeader);
                }
                let ns = usize::from(seg[0]);
                if ns == 0 || ns > frame.num_comps || seg.len() < 1 + ns * 2 + 3 {
                    return Err(ImageDecodeError::InvalidHeader);
                }
                let mut scan_comps = [0usize; 3];
                for i in 0..ns {
                    let cid = seg[1 + i * 2];
                    let tbls = seg[2 + i * 2];
                    let dc = tbls >> 4;
                    let ac = tbls & 0x0F;
                    if dc >= 4 || ac >= 4 {
                        return Err(ImageDecodeError::InvalidHeader);
                    }
                    let idx = (0..frame.num_comps)
                        .find(|&c| frame.comps[c].id == cid)
                        .ok_or(ImageDecodeError::InvalidHeader)?;
                    frame.comps[idx].dc_tbl = dc;
                    frame.comps[idx].ac_tbl = ac;
                    scan_comps[i] = idx;
                }
                let ss = usize::from(seg[1 + ns * 2]);
                let se = usize::from(seg[2 + ns * 2]);
                let ahal = seg[3 + ns * 2];
                let ah = ahal >> 4;
                let al = ahal & 0x0F;
                if ss > se
                    || se >= 64
                    || (ss == 0 && se != 0)
                    || (ss > 0 && ns != 1)
                    || al > 13
                    || ah > 13
                    || (ah > 0 && ah != al + 1)
                {
                    return Err(ImageDecodeError::InvalidHeader);
                }

                let mut br = JpegBitReader::new(src, frame.pos);
                if !(dc_only && ss > 0) {
                    for c in &mut frame.comps[..frame.num_comps] {
                        c.dc_pred = 0;
                    }
                    decode_scan(
                        &mut br,
                        frame,
                        &scan_comps[..ns],
                        ss,
                        se,
                        ah,
                        al,
                        mcu_cols,
                        mcu_rows,
                        &comp_bw,
                        &comp_base_blk,
                        stride_coeffs,
                        coeff_scratch,
                    )?;
                    scans_decoded += 1;
                }
                frame.pos = br.skip_to_next_marker();
            }
            _ => {}
        }
    }

    if scans_decoded == 0 {
        return Err(ImageDecodeError::InvalidHeader);
    }

    reconstruct_image(
        frame,
        mcu_cols,
        mcu_rows,
        out_w,
        out_h,
        scale_shift,
        stride_coeffs,
        &comp_bw,
        &comp_base_blk,
        coeff_scratch,
        dst,
    );

    Ok(DecodedImageMeta {
        width: out_w as u16,
        height: out_h as u16,
        byte_len,
    })
}

#[allow(clippy::too_many_arguments)]
fn decode_scan(
    br: &mut JpegBitReader<'_>,
    frame: &mut ProgFrame<'_>,
    scan_comps: &[usize],
    ss: usize,
    se: usize,
    ah: u8,
    al: u8,
    mcu_cols: usize,
    mcu_rows: usize,
    comp_bw: &[usize; 3],
    comp_base_blk: &[usize; 3],
    stride_coeffs: usize,
    coeff_scratch: &mut [i16],
) -> Result<(), ImageDecodeError> {
    let mut eobrun = 0usize;
    let mut mcu_done = 0usize;
    let ri = frame.restart_interval;

    if scan_comps.len() == 1 {
        let c = scan_comps[0];
        let bw_actual = frame
            .width
            .div_ceil(8 * frame.max_h / usize::from(frame.comps[c].h_samp));
        let bh_actual = frame
            .height
            .div_ceil(8 * frame.max_v / usize::from(frame.comps[c].v_samp));
        let bw_stride = comp_bw[c];
        let base = comp_base_blk[c];
        for by in 0..bh_actual {
            for bx in 0..bw_actual {
                if ri > 0 && mcu_done > 0 && mcu_done.is_multiple_of(ri) {
                    br.align_and_skip_rst();
                    frame.comps[c].dc_pred = 0;
                    eobrun = 0;
                }
                let blk_off = (base + by * bw_stride + bx) * stride_coeffs;
                let blk = &mut coeff_scratch[blk_off..blk_off + stride_coeffs];
                decode_prog_block(br, &mut frame.comps[c], frame.dc_tables, frame.ac_tables, ss, se, ah, al, &mut eobrun, blk)?;
                mcu_done += 1;
            }
        }
    } else {
        for my in 0..mcu_rows {
            for mx in 0..mcu_cols {
                if ri > 0 && mcu_done > 0 && mcu_done.is_multiple_of(ri) {
                    br.align_and_skip_rst();
                    for &c in scan_comps {
                        frame.comps[c].dc_pred = 0;
                    }
                    eobrun = 0;
                }
                for &c in scan_comps {
                    let hs = usize::from(frame.comps[c].h_samp);
                    let vs = usize::from(frame.comps[c].v_samp);
                    let bw_stride = comp_bw[c];
                    let base = comp_base_blk[c];
                    for vy in 0..vs {
                        for vx in 0..hs {
                            let bx = mx * hs + vx;
                            let by = my * vs + vy;
                            let blk_off = (base + by * bw_stride + bx) * stride_coeffs;
                            let blk = &mut coeff_scratch[blk_off..blk_off + stride_coeffs];
                            decode_prog_block(
                                br,
                                &mut frame.comps[c],
                                frame.dc_tables,
                                frame.ac_tables,
                                ss,
                                se,
                                ah,
                                al,
                                &mut eobrun,
                                blk,
                            )?;
                        }
                    }
                }
                mcu_done += 1;
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn decode_prog_block(
    br: &mut JpegBitReader<'_>,
    comp: &mut Component,
    dc_tables: &[JpegHuffTable; 4],
    ac_tables: &[JpegHuffTable; 4],
    ss: usize,
    se: usize,
    ah: u8,
    al: u8,
    eobrun: &mut usize,
    blk: &mut [i16],
) -> Result<(), ImageDecodeError> {
    if ss == 0 {
        if ah == 0 {
            let tbl = &dc_tables[usize::from(comp.dc_tbl)];
            let cat = br.decode_huff(tbl)?;
            if cat > 11 {
                return Err(ImageDecodeError::InvalidHeader);
            }
            let diff = extend_sign(br.read_bits(cat)?, cat);
            comp.dc_pred = comp.dc_pred.wrapping_add(diff);
            blk[0] = comp.dc_pred.wrapping_shl(u32::from(al)) as i16;
        } else {
            let bit = br.read_bit()?;
            if bit != 0 {
                blk[0] |= 1i16 << al;
            }
        }
        return Ok(());
    }

    let tbl = &ac_tables[usize::from(comp.ac_tbl)];
    if ah == 0 {
        if *eobrun > 0 {
            *eobrun -= 1;
            return Ok(());
        }
        let mut k = ss;
        while k <= se {
            let sym = br.decode_huff(tbl)?;
            let run = usize::from(sym >> 4);
            let cat = sym & 0x0F;
            if cat == 0 {
                if run == 15 {
                    k += 16;
                } else {
                    let extra = if run > 0 { br.read_bits(run as u8)? as usize } else { 0 };
                    *eobrun = (1usize << run) + extra - 1;
                    break;
                }
            } else {
                k += run;
                if k > se || cat > 10 {
                    return Err(ImageDecodeError::InvalidHeader);
                }
                let val = extend_sign(br.read_bits(cat)?, cat);
                blk[k] = val.wrapping_shl(u32::from(al)) as i16;
                k += 1;
            }
        }
        return Ok(());
    }

    // AC refinement scan (ITU-T T.81 §G.1.2.3)
    let p1 = 1i16 << al;
    let m1 = (-1i16) << al;
    let mut k = ss;
    if *eobrun == 0 {
        while k <= se {
            let sym = br.decode_huff(tbl)?;
            let mut run = usize::from(sym >> 4);
            let cat = sym & 0x0F;
            let new_val = if cat == 0 {
                if run < 15 {
                    let extra = if run > 0 { br.read_bits(run as u8)? as usize } else { 0 };
                    *eobrun = (1usize << run) + extra;
                    break;
                }
                0i16
            } else if cat == 1 {
                if br.read_bit()? != 0 { p1 } else { m1 }
            } else {
                return Err(ImageDecodeError::InvalidHeader);
            };

            while k <= se {
                if blk[k] != 0 {
                    if br.read_bit()? != 0 && (blk[k].unsigned_abs() & (p1 as u16)) == 0 {
                        blk[k] = if blk[k] > 0 { blk[k].wrapping_add(p1) } else { blk[k].wrapping_add(m1) };
                    }
                } else if run == 0 {
                    blk[k] = new_val;
                    k += 1;
                    break;
                } else {
                    run -= 1;
                }
                k += 1;
            }
        }
    }

    if *eobrun > 0 {
        while k <= se {
            if blk[k] != 0 && br.read_bit()? != 0 && (blk[k].unsigned_abs() & (p1 as u16)) == 0 {
                blk[k] = if blk[k] > 0 { blk[k].wrapping_add(p1) } else { blk[k].wrapping_add(m1) };
            }
            k += 1;
        }
        *eobrun -= 1;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn reconstruct_image(
    frame: &ProgFrame<'_>,
    mcu_cols: usize,
    mcu_rows: usize,
    out_w: usize,
    out_h: usize,
    scale_shift: u8,
    stride_coeffs: usize,
    comp_bw: &[usize; 3],
    comp_base_blk: &[usize; 3],
    coeff_scratch: &[i16],
    dst: &mut [u8],
) {
    let h0 = usize::from(frame.comps[0].h_samp);
    let v0 = usize::from(frame.comps[0].v_samp);
    let mut y_blocks = [[0u8; 64]; 4];
    let mut cb_block = [128u8; 64];
    let mut cr_block = [128u8; 64];

    let dequant_idct = |c: usize, bx: usize, by: usize, out: &mut [u8; 64]| {
        let blk_off = (comp_base_blk[c] + by * comp_bw[c] + bx) * stride_coeffs;
        let qt = &frame.qtables[usize::from(frame.comps[c].q_idx)];
        let mut coeffs = [0i32; 64];
        coeffs[0] = i32::from(coeff_scratch[blk_off]).saturating_mul(i32::from(qt[0]));
        if stride_coeffs == 64 {
            for k in 1..64 {
                let v = coeff_scratch[blk_off + k];
                if v != 0 {
                    coeffs[ZIGZAG[k]] = i32::from(v).saturating_mul(i32::from(qt[k]));
                }
            }
        }
        idct_scaled(&coeffs, scale_shift, out);
    };

    for my in 0..mcu_rows {
        for mx in 0..mcu_cols {
            for vy in 0..v0 {
                for vx in 0..h0 {
                    dequant_idct(0, mx * h0 + vx, my * v0 + vy, &mut y_blocks[vy * h0 + vx]);
                }
            }
            if frame.num_comps == 3 {
                dequant_idct(1, mx, my, &mut cb_block);
                dequant_idct(2, mx, my, &mut cr_block);
            }
            write_mcu_scaled(
                dst,
                out_w,
                out_h,
                mx,
                my,
                h0,
                v0,
                frame.num_comps,
                scale_shift,
                &y_blocks,
                &cb_block,
                &cr_block,
            );
        }
    }
}
