//! Zero-allocation `#![no_std]` runtime PNG decoder -> GS `PSMCT32` RGBA (`[R, G, B, a_gs]`).
//! Supports non-interlaced and Adam7 interlaced PNGs with bit depths `1, 2, 4, 8, 16` across
//! Grayscale (0), RGB (2), Indexed/PLTE+tRNS (3), Grayscale+Alpha (4), and RGBA (6).

use ps2_io::deflate::{inflate_zlib_iter_stream, DeflateError};

use crate::image_decode::{srgb_alpha_to_gs, DecodedImageMeta, ImageDecodeError};

const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

const MAX_PNG_DIM: usize = 1024;
/// Worst-case uncompressed PNG scanline: 1024 px * 4 channels * 16-bit = 8192 bytes.
const MAX_ROW_BYTES: usize = MAX_PNG_DIM * 4 * 2;

struct PngStreamScratch {
    window: [u8; 32_768],
    rows: [[u8; MAX_ROW_BYTES]; 2],
}

impl PngStreamScratch {
    const fn new() -> Self {
        Self {
            window: [0u8; 32_768],
            rows: [[0u8; MAX_ROW_BYTES]; 2],
        }
    }
}

#[cfg(target_arch = "mips")]
static PNG_STREAM_SCRATCH: ps2_hal::critical::CriticalBorrowCell<PngStreamScratch> =
    ps2_hal::critical::CriticalBorrowCell::new(PngStreamScratch::new());

fn with_png_scratch<R>(
    f: impl FnOnce(&mut PngStreamScratch) -> Result<R, ImageDecodeError>,
) -> Result<R, ImageDecodeError> {
    #[cfg(target_arch = "mips")]
    {
        PNG_STREAM_SCRATCH
            .try_with(f)
            .ok_or(ImageDecodeError::BufferTooSmall)?
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let mut scratch = PngStreamScratch::new();
        f(&mut scratch)
    }
}

const ADAM7_X0: [usize; 7] = [0, 4, 0, 2, 0, 1, 0];
const ADAM7_Y0: [usize; 7] = [0, 0, 4, 0, 2, 0, 1];
const ADAM7_DX: [usize; 7] = [8, 8, 4, 4, 2, 2, 1];
const ADAM7_DY: [usize; 7] = [8, 8, 8, 4, 4, 2, 2];

#[inline]
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let ai = i32::from(a);
    let bi = i32::from(b);
    let ci = i32::from(c);
    let p = ai + bi - ci;
    let pa = (p - ai).abs();
    let pb = (p - bi).abs();
    let pc = (p - ci).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Decodes a PNG image (single- or multi-IDAT, non-interlaced or Adam7) into GS `PSMCT32` RGBA.
///
/// Only requires `dst.len() >= width * height * 4` bytes thanks to streaming scanline decoding.
pub fn decode_png_to_gs_rgba(
    src: &[u8],
    dst: &mut [u8],
) -> Result<DecodedImageMeta, ImageDecodeError> {
    decode_png_inner(src, dst)
}

/// Decodes a PNG image into GS `PSMCT32` RGBA.
///
/// Retained for source compatibility; multi-IDAT PNGs are now streamed directly without requiring
/// `idat_scratch` to hold concatenated IDAT chunks.
pub fn decode_png_to_gs_rgba_with_scratch(
    src: &[u8],
    _idat_scratch: &mut [u8],
    dst: &mut [u8],
) -> Result<DecodedImageMeta, ImageDecodeError> {
    decode_png_inner(src, dst)
}

struct PngMeta {
    width: usize,
    height: usize,
    bit_depth: u8,
    color_type: u8,
    interlace: u8,
    channels: usize,
    palette: [[u8; 3]; 256],
    palette_len: usize,
    trns_alpha: [u8; 256],
    trns_rgb: Option<[u16; 3]>,
    trns_gray: Option<u16>,
}

fn valid_depth(color_type: u8, bit_depth: u8) -> bool {
    match color_type {
        0 => matches!(bit_depth, 1 | 2 | 4 | 8 | 16),
        2 | 4 | 6 => matches!(bit_depth, 8 | 16),
        3 => matches!(bit_depth, 1 | 2 | 4 | 8),
        _ => false,
    }
}

#[inline]
fn row_byte_len(width: usize, channels: usize, bit_depth: u8) -> usize {
    (width * channels * usize::from(bit_depth)).div_ceil(8)
}

fn unfilter_row(
    cur: &mut [u8],
    prev: Option<&[u8]>,
    filter: u8,
    filter_bpp: usize,
) -> Result<(), DeflateError> {
    let row_bytes = cur.len();
    match filter {
        0 => {}
        1 => {
            for i in filter_bpp..row_bytes {
                cur[i] = cur[i].wrapping_add(cur[i - filter_bpp]);
            }
        }
        2 => {
            if let Some(p) = prev {
                for i in 0..row_bytes {
                    cur[i] = cur[i].wrapping_add(p[i]);
                }
            }
        }
        3 => {
            for i in 0..row_bytes {
                let a = if i >= filter_bpp {
                    u16::from(cur[i - filter_bpp])
                } else {
                    0
                };
                let b = prev.map_or(0, |p| u16::from(p[i]));
                cur[i] = cur[i].wrapping_add(((a + b) >> 1) as u8);
            }
        }
        4 => {
            for i in 0..row_bytes {
                let a = if i >= filter_bpp {
                    cur[i - filter_bpp]
                } else {
                    0
                };
                let b = prev.map_or(0, |p| p[i]);
                let c = match (prev, i >= filter_bpp) {
                    (Some(p), true) => p[i - filter_bpp],
                    _ => 0,
                };
                cur[i] = cur[i].wrapping_add(paeth(a, b, c));
            }
        }
        _ => return Err(DeflateError::InvalidHeader),
    }
    Ok(())
}

#[inline]
fn extract_sub_byte(row: &[u8], x: usize, bit_depth: u8) -> u8 {
    let bd = usize::from(bit_depth);
    let ppb = 8 / bd;
    let byte = row[x / ppb];
    let shift = 8 - bd - (x % ppb) * bd;
    let mask = (1u8 << bd) - 1;
    (byte >> shift) & mask
}

#[inline]
fn scale_sub_byte_gray(val: u8, bit_depth: u8) -> u8 {
    match bit_depth {
        1 => if val != 0 { 255 } else { 0 },
        2 => val * 85,
        4 => val * 17,
        _ => val,
    }
}

#[inline]
fn decode_pixel(meta: &PngMeta, row: &[u8], x: usize) -> [u8; 4] {
    match (meta.color_type, meta.bit_depth) {
        (0, 1 | 2 | 4) => {
            let raw = extract_sub_byte(row, x, meta.bit_depth);
            let v = scale_sub_byte_gray(raw, meta.bit_depth);
            let a = if meta.trns_gray == Some(u16::from(raw)) { 0 } else { 0x80 };
            [v, v, v, a]
        }
        (0, 8) => {
            let v = row[x];
            let a = if meta.trns_gray == Some(u16::from(v)) { 0 } else { 0x80 };
            [v, v, v, a]
        }
        (0, 16) => {
            let raw = u16::from_be_bytes([row[x * 2], row[x * 2 + 1]]);
            let v = row[x * 2];
            let a = if meta.trns_gray == Some(raw) { 0 } else { 0x80 };
            [v, v, v, a]
        }
        (2, 8) => {
            let sp = x * 3;
            let (r, g, b) = (row[sp], row[sp + 1], row[sp + 2]);
            let a = if meta.trns_rgb == Some([u16::from(r), u16::from(g), u16::from(b)]) {
                0
            } else {
                0x80
            };
            [r, g, b, a]
        }
        (2, 16) => {
            let sp = x * 6;
            let r16 = u16::from_be_bytes([row[sp], row[sp + 1]]);
            let g16 = u16::from_be_bytes([row[sp + 2], row[sp + 3]]);
            let b16 = u16::from_be_bytes([row[sp + 4], row[sp + 5]]);
            let a = if meta.trns_rgb == Some([r16, g16, b16]) { 0 } else { 0x80 };
            [row[sp], row[sp + 2], row[sp + 4], a]
        }
        (3, 1 | 2 | 4 | 8) => {
            let idx = if meta.bit_depth == 8 {
                usize::from(row[x])
            } else {
                usize::from(extract_sub_byte(row, x, meta.bit_depth))
            };
            let [r, g, b] = if idx < meta.palette_len {
                meta.palette[idx]
            } else {
                [0, 0, 0]
            };
            [r, g, b, srgb_alpha_to_gs(meta.trns_alpha[idx])]
        }
        (4, 8) => {
            let v = row[x * 2];
            [v, v, v, srgb_alpha_to_gs(row[x * 2 + 1])]
        }
        (4, 16) => {
            let v = row[x * 4];
            [v, v, v, srgb_alpha_to_gs(row[x * 4 + 2])]
        }
        (6, 8) => {
            let sp = x * 4;
            [row[sp], row[sp + 1], row[sp + 2], srgb_alpha_to_gs(row[sp + 3])]
        }
        (6, 16) => {
            let sp = x * 8;
            [row[sp], row[sp + 2], row[sp + 4], srgb_alpha_to_gs(row[sp + 6])]
        }
        _ => [0, 0, 0, 0x80],
    }
}

#[derive(Clone, Copy)]
struct PassParams {
    pw: usize,
    ph: usize,
    rb: usize,
    x0: usize,
    y0: usize,
    dx: usize,
    dy: usize,
}

fn next_pass_params(meta: &PngMeta, mut pass_idx: usize) -> Option<(usize, PassParams)> {
    if meta.interlace == 0 {
        if pass_idx > 0 {
            return None;
        }
        return Some((
            0,
            PassParams {
                pw: meta.width,
                ph: meta.height,
                rb: row_byte_len(meta.width, meta.channels, meta.bit_depth),
                x0: 0,
                y0: 0,
                dx: 1,
                dy: 1,
            },
        ));
    }
    while pass_idx < 7 {
        let pw = if meta.width > ADAM7_X0[pass_idx] {
            (meta.width - ADAM7_X0[pass_idx]).div_ceil(ADAM7_DX[pass_idx])
        } else {
            0
        };
        let ph = if meta.height > ADAM7_Y0[pass_idx] {
            (meta.height - ADAM7_Y0[pass_idx]).div_ceil(ADAM7_DY[pass_idx])
        } else {
            0
        };
        if pw > 0 && ph > 0 {
            return Some((
                pass_idx,
                PassParams {
                    pw,
                    ph,
                    rb: row_byte_len(pw, meta.channels, meta.bit_depth),
                    x0: ADAM7_X0[pass_idx],
                    y0: ADAM7_Y0[pass_idx],
                    dx: ADAM7_DX[pass_idx],
                    dy: ADAM7_DY[pass_idx],
                },
            ));
        }
        pass_idx += 1;
    }
    None
}

fn decode_png_inner(src: &[u8], dst: &mut [u8]) -> Result<DecodedImageMeta, ImageDecodeError> {
    if src.len() < 33 || src[0..8] != PNG_SIG {
        return Err(ImageDecodeError::InvalidHeader);
    }

    let mut pos = 8usize;
    let mut ihdr_seen = false;
    let mut meta = PngMeta {
        width: 0,
        height: 0,
        bit_depth: 8,
        color_type: 0,
        interlace: 0,
        channels: 1,
        palette: [[0u8; 3]; 256],
        palette_len: 0,
        trns_alpha: [255u8; 256],
        trns_rgb: None,
        trns_gray: None,
    };

    let mut first_idat_pos: Option<usize> = None;
    let mut idat_count = 0usize;

    while pos + 12 <= src.len() {
        let len = u32::from_be_bytes([src[pos], src[pos + 1], src[pos + 2], src[pos + 3]]) as usize;
        let kind = &src[pos + 4..pos + 8];
        let data_start = pos + 8;
        let Some(data_end) = data_start.checked_add(len) else {
            return Err(ImageDecodeError::InvalidHeader);
        };
        let Some(next_pos) = data_end.checked_add(4) else {
            return Err(ImageDecodeError::InvalidHeader);
        };
        if next_pos > src.len() {
            return Err(ImageDecodeError::InvalidHeader);
        }
        let chunk = &src[data_start..data_end];

        match kind {
            b"IHDR" => {
                if len != 13 || ihdr_seen || idat_count != 0 {
                    return Err(ImageDecodeError::InvalidHeader);
                }
                meta.width = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as usize;
                meta.height = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]) as usize;
                meta.bit_depth = chunk[8];
                meta.color_type = chunk[9];
                let compression = chunk[10];
                let filter = chunk[11];
                meta.interlace = chunk[12];
                if meta.width == 0
                    || meta.height == 0
                    || meta.width > MAX_PNG_DIM
                    || meta.height > MAX_PNG_DIM
                {
                    return Err(ImageDecodeError::InvalidHeader);
                }
                if compression != 0 || filter != 0 || meta.interlace > 1 {
                    return Err(ImageDecodeError::UnsupportedFormat);
                }
                if !valid_depth(meta.color_type, meta.bit_depth) {
                    return Err(ImageDecodeError::UnsupportedBpp);
                }
                meta.channels = match meta.color_type {
                    0 | 3 => 1,
                    2 => 3,
                    4 => 2,
                    6 => 4,
                    _ => return Err(ImageDecodeError::UnsupportedBpp),
                };
                ihdr_seen = true;
            }
            b"PLTE" => {
                if !len.is_multiple_of(3) || len / 3 > 256 {
                    return Err(ImageDecodeError::InvalidHeader);
                }
                meta.palette_len = len / 3;
                for i in 0..meta.palette_len {
                    meta.palette[i] = [chunk[i * 3], chunk[i * 3 + 1], chunk[i * 3 + 2]];
                }
            }
            b"tRNS" => match meta.color_type {
                3 => {
                    let n = len.min(256);
                    meta.trns_alpha[..n].copy_from_slice(&chunk[..n]);
                }
                0 if len >= 2 => {
                    meta.trns_gray = Some(u16::from_be_bytes([chunk[0], chunk[1]]));
                }
                2 if len >= 6 => {
                    meta.trns_rgb = Some([
                        u16::from_be_bytes([chunk[0], chunk[1]]),
                        u16::from_be_bytes([chunk[2], chunk[3]]),
                        u16::from_be_bytes([chunk[4], chunk[5]]),
                    ]);
                }
                _ => {}
            },
            b"IDAT" => {
                if first_idat_pos.is_none() {
                    first_idat_pos = Some(pos);
                }
                idat_count += 1;
            }
            b"IEND" => break,
            _ => {}
        }
        pos = next_pos;
    }

    let Some(idat_scan_start) = first_idat_pos else {
        return Err(ImageDecodeError::InvalidHeader);
    };
    if !ihdr_seen || idat_count == 0 || (meta.color_type == 3 && meta.palette_len == 0) {
        return Err(ImageDecodeError::InvalidHeader);
    }

    let byte_len = meta
        .width
        .checked_mul(meta.height)
        .and_then(|n| n.checked_mul(4))
        .ok_or(ImageDecodeError::InvalidHeader)?;
    if dst.len() < byte_len {
        return Err(ImageDecodeError::BufferTooSmall);
    }
    let filter_bpp = (meta.channels * usize::from(meta.bit_depth)).div_ceil(8).max(1);

    let mut raw_len = 0usize;
    let mut check_idx = 0usize;
    while let Some((idx, pass)) = next_pass_params(&meta, check_idx) {
        if pass.rb > MAX_ROW_BYTES {
            return Err(ImageDecodeError::InvalidHeader);
        }
        let pass_bytes = pass
            .ph
            .checked_mul(1 + pass.rb)
            .ok_or(ImageDecodeError::InvalidHeader)?;
        raw_len = raw_len
            .checked_add(pass_bytes)
            .ok_or(ImageDecodeError::InvalidHeader)?;
        check_idx = idx + 1;
    }

    let mut cur_pass = next_pass_params(&meta, 0);
    let mut py = 0usize;
    let mut col = 0usize;
    let mut filter = 0u8;
    let mut cur_buf = 0usize;
    let mut scan_pos = idat_scan_start;

    let written = with_png_scratch(|scratch| {
        let window = &mut scratch.window;
        let rows = &mut scratch.rows;

        let next_idat = || -> Option<&[u8]> {
            while scan_pos + 12 <= src.len() {
                let len = u32::from_be_bytes([
                    src[scan_pos],
                    src[scan_pos + 1],
                    src[scan_pos + 2],
                    src[scan_pos + 3],
                ]) as usize;
                let kind = &src[scan_pos + 4..scan_pos + 8];
                let data_start = scan_pos + 8;
                let data_end = data_start.checked_add(len)?;
                let next_pos = data_end.checked_add(4)?;
                if next_pos > src.len() {
                    return None;
                }
                scan_pos = next_pos;
                if kind == b"IEND" {
                    return None;
                }
                if kind == b"IDAT" && len > 0 {
                    return Some(&src[data_start..data_end]);
                }
            }
            None
        };

        inflate_zlib_iter_stream(next_idat, window, |b| {
            let Some((pass_idx, pass)) = cur_pass else {
                return Err(DeflateError::OutputTooSmall);
            };
            if col == 0 {
                if b > 4 {
                    return Err(DeflateError::InvalidHeader);
                }
                filter = b;
                col = 1;
                return Ok(());
            }
            rows[cur_buf][col - 1] = b;
            col += 1;
            if col - 1 == pass.rb {
                let (r0, r1) = rows.split_at_mut(1);
                let (cur_slice, prev_slice) = if cur_buf == 0 {
                    (&mut r0[0][..pass.rb], &r1[0][..pass.rb])
                } else {
                    (&mut r1[0][..pass.rb], &r0[0][..pass.rb])
                };
                let prev = if py > 0 { Some(prev_slice) } else { None };
                unfilter_row(cur_slice, prev, filter, filter_bpp)?;

                let oy = pass.y0 + py * pass.dy;
                for px_i in 0..pass.pw {
                    let ox = pass.x0 + px_i * pass.dx;
                    let px = decode_pixel(&meta, cur_slice, px_i);
                    let dp = (oy * meta.width + ox) * 4;
                    dst[dp..dp + 4].copy_from_slice(&px);
                }

                cur_buf ^= 1;
                col = 0;
                py += 1;
                if py == pass.ph {
                    py = 0;
                    cur_pass = next_pass_params(&meta, pass_idx + 1);
                }
            }
            Ok(())
        })
        .map_err(|_| ImageDecodeError::InvalidHeader)
    })?;

    if written != raw_len || cur_pass.is_some() {
        return Err(ImageDecodeError::InvalidHeader);
    }

    Ok(DecodedImageMeta {
        width: meta.width as u16,
        height: meta.height as u16,
        byte_len,
    })
}
