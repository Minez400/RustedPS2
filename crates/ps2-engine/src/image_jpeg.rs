//! Zero-allocation `#![no_std]` runtime JPEG (`SOF0`, `SOF1`, `SOF2` progressive) decoder
//! with direct scaled IDCT (`1/1`, `1/2`, `1/4`, `1/8`) into GS `PSMCT32` RGBA (`[R, G, B, 0x80]`).

use crate::image_decode::{DecodedImageMeta, ImageDecodeError};
use crate::image_jpeg_core::{
    choose_scale_shift, extend_sign, idct_scaled, parse_dht, parse_dqt, write_mcu_scaled,
    Component, JpegBitReader, JpegHuffTable, ZIGZAG,
};
use crate::image_jpeg_prog::{decode_progressive_jpeg, ProgFrame};

const MAX_JPEG_DIM: usize = 4096;

fn decode_seq_block(
    br: &mut JpegBitReader<'_>,
    comp: &mut Component,
    qtable: &[u16; 64],
    dc_tbl: &JpegHuffTable,
    ac_tbl: &JpegHuffTable,
    scale_shift: u8,
    out_px: &mut [u8; 64],
) -> Result<(), ImageDecodeError> {
    let mut coeffs = [0i32; 64];
    let dc_cat = br.decode_huff(dc_tbl)?;
    if dc_cat > 11 {
        return Err(ImageDecodeError::InvalidHeader);
    }
    let dc_diff = extend_sign(br.read_bits(dc_cat)?, dc_cat);
    comp.dc_pred = comp.dc_pred.wrapping_add(dc_diff);
    coeffs[0] = comp.dc_pred * i32::from(qtable[0]);

    let mut k = 1usize;
    while k < 64 {
        let sym = br.decode_huff(ac_tbl)?;
        if sym == 0x00 {
            break;
        }
        let run = usize::from(sym >> 4);
        let cat = sym & 0x0F;
        if sym == 0xF0 {
            k += 16;
            continue;
        }
        k += run;
        if k >= 64 || cat > 10 {
            return Err(ImageDecodeError::InvalidHeader);
        }
        let val = extend_sign(br.read_bits(cat)?, cat);
        coeffs[ZIGZAG[k]] = val * i32::from(qtable[k]);
        k += 1;
    }

    idct_scaled(&coeffs, scale_shift, out_px);
    Ok(())
}

/// Decodes a Baseline (`SOF0`), Extended Sequential (`SOF1`), or small Progressive (`SOF2`) JPEG
/// into GS `PSMCT32` RGBA (`[R, G, B, 0x80]`).
pub fn decode_jpeg_to_gs_rgba(
    src: &[u8],
    dst: &mut [u8],
) -> Result<DecodedImageMeta, ImageDecodeError> {
    let mut small_scratch = [0i16; 4096];
    decode_jpeg_with_max_dim(src, 1024, &mut small_scratch, dst)
}

/// Decodes any `SOF0`/`SOF1`/`SOF2` JPEG up to `4096x4096` into GS `PSMCT32` RGBA,
/// automatically applying scaled IDCT (`1/2`, `1/4`, `1/8`) when dimensions exceed `max_dim`.
pub fn decode_jpeg_with_max_dim(
    src: &[u8],
    max_dim: u16,
    coeff_scratch: &mut [i16],
    dst: &mut [u8],
) -> Result<DecodedImageMeta, ImageDecodeError> {
    if src.len() < 4 || src[0] != 0xFF || src[1] != 0xD8 {
        return Err(ImageDecodeError::InvalidHeader);
    }

    let max_dim_us = usize::from(max_dim.max(8));
    let mut qtables = [[1u16; 64]; 4];
    let mut dc_tables = [JpegHuffTable::EMPTY; 4];
    let mut ac_tables = [JpegHuffTable::EMPTY; 4];
    let mut comps = [Component::EMPTY; 3];
    let mut num_comps = 0usize;
    let mut width = 0usize;
    let mut height = 0usize;
    let mut max_h = 1usize;
    let mut max_v = 1usize;
    let mut restart_interval = 0usize;
    let mut sof_seen = false;
    let mut is_progressive = false;
    let mut sos_data_start = None;

    let mut pos = 2usize;
    while pos + 1 < src.len() {
        let marker_start = pos;
        while pos < src.len() && src[pos] != 0xFF {
            pos += 1;
        }
        while pos < src.len() && src[pos] == 0xFF {
            pos += 1;
        }
        if pos >= src.len() {
            break;
        }
        let marker = src[pos];
        pos += 1;

        if marker == 0xD9 {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if pos + 2 > src.len() {
            return Err(ImageDecodeError::InvalidHeader);
        }
        let seg_len = u16::from_be_bytes([src[pos], src[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > src.len() {
            return Err(ImageDecodeError::InvalidHeader);
        }
        let seg = &src[pos + 2..pos + seg_len];
        pos += seg_len;

        match marker {
            0xDB => parse_dqt(seg, &mut qtables)?,
            0xC4 => parse_dht(seg, &mut dc_tables, &mut ac_tables)?,
            0xDD => {
                if seg.len() < 2 {
                    return Err(ImageDecodeError::InvalidHeader);
                }
                restart_interval = u16::from_be_bytes([seg[0], seg[1]]) as usize;
            }
            0xC0..=0xC2 => {
                if seg.len() < 6 {
                    return Err(ImageDecodeError::InvalidHeader);
                }
                if seg[0] != 8 {
                    return Err(ImageDecodeError::UnsupportedBpp);
                }
                height = u16::from_be_bytes([seg[1], seg[2]]) as usize;
                width = u16::from_be_bytes([seg[3], seg[4]]) as usize;
                num_comps = usize::from(seg[5]);
                if width == 0
                    || height == 0
                    || width > MAX_JPEG_DIM
                    || height > MAX_JPEG_DIM
                    || !matches!(num_comps, 1 | 3)
                    || seg.len() < 6 + num_comps * 3
                {
                    return Err(ImageDecodeError::UnsupportedFormat);
                }
                max_h = 1;
                max_v = 1;
                for c in 0..num_comps {
                    let id = seg[6 + c * 3];
                    let samp = seg[7 + c * 3];
                    let q_idx = seg[8 + c * 3];
                    let hs = samp >> 4;
                    let vs = samp & 0x0F;
                    if hs == 0
                        || vs == 0
                        || hs > 2
                        || vs > 2
                        || q_idx >= 4
                        || (c > 0 && (hs != 1 || vs != 1))
                    {
                        return Err(ImageDecodeError::UnsupportedFormat);
                    }
                    max_h = max_h.max(usize::from(hs));
                    max_v = max_v.max(usize::from(vs));
                    comps[c] = Component {
                        id,
                        h_samp: hs,
                        v_samp: vs,
                        q_idx,
                        dc_tbl: 0,
                        ac_tbl: 0,
                        dc_pred: 0,
                    };
                }
                sof_seen = true;
                is_progressive = marker == 0xC2;
            }
            0xDA => {
                if !sof_seen || seg.is_empty() {
                    return Err(ImageDecodeError::InvalidHeader);
                }
                if is_progressive {
                    let mut frame = ProgFrame {
                        src,
                        pos: marker_start,
                        width,
                        height,
                        num_comps,
                        max_h,
                        max_v,
                        restart_interval,
                        qtables: &mut qtables,
                        dc_tables: &mut dc_tables,
                        ac_tables: &mut ac_tables,
                        comps: &mut comps,
                    };
                    return decode_progressive_jpeg(&mut frame, max_dim_us, coeff_scratch, dst);
                }
                let ns = usize::from(seg[0]);
                if ns != num_comps || seg.len() < 1 + ns * 2 {
                    return Err(ImageDecodeError::UnsupportedFormat);
                }
                for i in 0..ns {
                    let cid = seg[1 + i * 2];
                    let tbls = seg[2 + i * 2];
                    let dc = tbls >> 4;
                    let ac = tbls & 0x0F;
                    if dc >= 4 || ac >= 4 {
                        return Err(ImageDecodeError::InvalidHeader);
                    }
                    let comp = comps[..num_comps]
                        .iter_mut()
                        .find(|c| c.id == cid)
                        .ok_or(ImageDecodeError::InvalidHeader)?;
                    comp.dc_tbl = dc;
                    comp.ac_tbl = ac;
                }
                sos_data_start = Some(pos);
                break;
            }
            _ => {}
        }
    }

    let data_start = sos_data_start.ok_or(ImageDecodeError::InvalidHeader)?;
    let scale_shift = choose_scale_shift(width, height, max_dim_us);
    let out_w = width.div_ceil(1usize << scale_shift);
    let out_h = height.div_ceil(1usize << scale_shift);
    let byte_len = out_w
        .checked_mul(out_h)
        .and_then(|n| n.checked_mul(4))
        .ok_or(ImageDecodeError::InvalidHeader)?;
    if dst.len() < byte_len {
        return Err(ImageDecodeError::BufferTooSmall);
    }

    let mcu_cols = width.div_ceil(max_h * 8);
    let mcu_rows = height.div_ceil(max_v * 8);
    let h0 = usize::from(comps[0].h_samp);
    let v0 = usize::from(comps[0].v_samp);

    let mut br = JpegBitReader::new(src, data_start);
    let mut mcu_done = 0usize;
    let mut y_blocks = [[0u8; 64]; 4];
    let mut cb_block = [128u8; 64];
    let mut cr_block = [128u8; 64];

    for my in 0..mcu_rows {
        for mx in 0..mcu_cols {
            if restart_interval > 0 && mcu_done > 0 && mcu_done.is_multiple_of(restart_interval) {
                br.align_and_skip_rst();
                for c in &mut comps[..num_comps] {
                    c.dc_pred = 0;
                }
            }

            let y_count = h0 * v0;
            for blk in y_blocks.iter_mut().take(y_count) {
                let qi = usize::from(comps[0].q_idx);
                let di = usize::from(comps[0].dc_tbl);
                let ai = usize::from(comps[0].ac_tbl);
                decode_seq_block(
                    &mut br,
                    &mut comps[0],
                    &qtables[qi],
                    &dc_tables[di],
                    &ac_tables[ai],
                    scale_shift,
                    blk,
                )?;
            }
            if num_comps == 3 {
                let qi1 = usize::from(comps[1].q_idx);
                let di1 = usize::from(comps[1].dc_tbl);
                let ai1 = usize::from(comps[1].ac_tbl);
                decode_seq_block(
                    &mut br,
                    &mut comps[1],
                    &qtables[qi1],
                    &dc_tables[di1],
                    &ac_tables[ai1],
                    scale_shift,
                    &mut cb_block,
                )?;
                let qi2 = usize::from(comps[2].q_idx);
                let di2 = usize::from(comps[2].dc_tbl);
                let ai2 = usize::from(comps[2].ac_tbl);
                decode_seq_block(
                    &mut br,
                    &mut comps[2],
                    &qtables[qi2],
                    &dc_tables[di2],
                    &ac_tables[ai2],
                    scale_shift,
                    &mut cr_block,
                )?;
            }

            write_mcu_scaled(
                dst,
                out_w,
                out_h,
                mx,
                my,
                h0,
                v0,
                num_comps,
                scale_shift,
                &y_blocks,
                &cb_block,
                &cr_block,
            );
            mcu_done += 1;
        }
    }

    Ok(DecodedImageMeta {
        width: out_w as u16,
        height: out_h as u16,
        byte_len,
    })
}
