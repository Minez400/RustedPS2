//! Zero-allocation `#![no_std]` runtime GIF87a/GIF89a (LZW) decoder -> GS `PSMCT32` RGBA.

use crate::image_decode::{DecodedImageMeta, ImageDecodeError};

/// Decodes the first frame of a GIF87a/GIF89a image (non-interlaced or 4-pass interlaced)
/// into GS `PSMCT32` RGBA (`[R, G, B, a_gs]`).
pub fn decode_gif_to_gs_rgba(
    src: &[u8],
    dst: &mut [u8],
) -> Result<DecodedImageMeta, ImageDecodeError> {
    if src.len() < 13 || (&src[0..6] != b"GIF87a" && &src[0..6] != b"GIF89a") {
        return Err(ImageDecodeError::InvalidHeader);
    }

    let screen_w = u16::from_le_bytes([src[6], src[7]]) as usize;
    let screen_h = u16::from_le_bytes([src[8], src[9]]) as usize;
    let packed = src[10];
    let bg_index = src[11];
    if screen_w == 0 || screen_h == 0 || screen_w > 1024 || screen_h > 1024 {
        return Err(ImageDecodeError::InvalidHeader);
    }
    let byte_len = screen_w
        .checked_mul(screen_h)
        .and_then(|n| n.checked_mul(4))
        .ok_or(ImageDecodeError::InvalidHeader)?;
    if dst.len() < byte_len {
        return Err(ImageDecodeError::BufferTooSmall);
    }

    let mut pos = 13usize;
    let mut gct = [[0u8; 3]; 256];
    let mut gct_len = 0usize;
    if (packed & 0x80) != 0 {
        gct_len = 1usize << ((packed & 0x07) + 1);
        let need = gct_len * 3;
        if pos + need > src.len() {
            return Err(ImageDecodeError::InvalidHeader);
        }
        for i in 0..gct_len {
            gct[i] = [src[pos + i * 3], src[pos + i * 3 + 1], src[pos + i * 3 + 2]];
        }
        pos += need;
    }

    let mut transparent_idx: Option<u8> = None;

    while pos < src.len() {
        let intro = src[pos];
        pos += 1;
        match intro {
            0x3B => break, // Trailer
            0x21 => {
                // Extension block
                if pos >= src.len() {
                    return Err(ImageDecodeError::InvalidHeader);
                }
                let label = src[pos];
                pos += 1;
                if label == 0xF9 && pos + 5 <= src.len() && src[pos] == 4 {
                    let flags = src[pos + 1];
                    if (flags & 0x01) != 0 {
                        transparent_idx = Some(src[pos + 4]);
                    } else {
                        transparent_idx = None;
                    }
                }
                pos = skip_sub_blocks(src, pos)?;
            }
            0x2C => {
                // Image Descriptor
                if pos + 9 > src.len() {
                    return Err(ImageDecodeError::InvalidHeader);
                }
                let img_left = u16::from_le_bytes([src[pos], src[pos + 1]]) as usize;
                let img_top = u16::from_le_bytes([src[pos + 2], src[pos + 3]]) as usize;
                let img_w = u16::from_le_bytes([src[pos + 4], src[pos + 5]]) as usize;
                let img_h = u16::from_le_bytes([src[pos + 6], src[pos + 7]]) as usize;
                let img_flags = src[pos + 8];
                pos += 9;

                let interlaced = (img_flags & 0x40) != 0;
                let mut lct = [[0u8; 3]; 256];
                let (pal, pal_len): (&[[u8; 3]; 256], usize) = if (img_flags & 0x80) != 0 {
                    let n = 1usize << ((img_flags & 0x07) + 1);
                    if pos + n * 3 > src.len() {
                        return Err(ImageDecodeError::InvalidHeader);
                    }
                    for i in 0..n {
                        lct[i] = [src[pos + i * 3], src[pos + i * 3 + 1], src[pos + i * 3 + 2]];
                    }
                    pos += n * 3;
                    (&lct, n)
                } else {
                    (&gct, gct_len)
                };

                // Initialize canvas to transparent (if transparency is used) or background color.
                let bg_px = if transparent_idx.is_some() || usize::from(bg_index) >= pal_len {
                    [0u8, 0, 0, 0]
                } else {
                    let c = pal[usize::from(bg_index)];
                    [c[0], c[1], c[2], 0x80]
                };
                for px in dst[..byte_len].as_chunks_mut::<4>().0 {
                    *px = bg_px;
                }

                if pos >= src.len() {
                    return Err(ImageDecodeError::InvalidHeader);
                }
                let min_code_size = src[pos];
                pos += 1;
                if !(2..=8).contains(&min_code_size) {
                    return Err(ImageDecodeError::InvalidHeader);
                }

                decode_lzw_frame(
                    src,
                    pos,
                    min_code_size,
                    screen_w,
                    screen_h,
                    img_left,
                    img_top,
                    img_w,
                    img_h,
                    interlaced,
                    pal,
                    pal_len,
                    transparent_idx,
                    dst,
                )?;

                return Ok(DecodedImageMeta {
                    width: screen_w as u16,
                    height: screen_h as u16,
                    byte_len,
                });
            }
            _ => return Err(ImageDecodeError::InvalidHeader),
        }
    }

    Err(ImageDecodeError::InvalidHeader)
}

fn skip_sub_blocks(src: &[u8], mut pos: usize) -> Result<usize, ImageDecodeError> {
    while pos < src.len() {
        let len = usize::from(src[pos]);
        pos += 1;
        if len == 0 {
            return Ok(pos);
        }
        pos = pos.checked_add(len).ok_or(ImageDecodeError::InvalidHeader)?;
        if pos > src.len() {
            return Err(ImageDecodeError::InvalidHeader);
        }
    }
    Err(ImageDecodeError::InvalidHeader)
}

struct GifBitStream<'a> {
    src: &'a [u8],
    pos: usize,
    blk_rem: usize,
    bit_buf: u32,
    bit_cnt: u8,
    done: bool,
}

impl<'a> GifBitStream<'a> {
    const fn new(src: &'a [u8], pos: usize) -> Self {
        Self {
            src,
            pos,
            blk_rem: 0,
            bit_buf: 0,
            bit_cnt: 0,
            done: false,
        }
    }

    fn next_byte(&mut self) -> Option<u8> {
        if self.done {
            return None;
        }
        if self.blk_rem == 0 {
            if self.pos >= self.src.len() {
                self.done = true;
                return None;
            }
            let len = usize::from(self.src[self.pos]);
            self.pos += 1;
            if len == 0 || self.pos + len > self.src.len() {
                self.done = true;
                return None;
            }
            self.blk_rem = len;
        }
        let b = self.src[self.pos];
        self.pos += 1;
        self.blk_rem -= 1;
        Some(b)
    }

    fn read_code(&mut self, bits: u8) -> Option<u16> {
        while self.bit_cnt < bits {
            let b = self.next_byte()?;
            self.bit_buf |= u32::from(b) << self.bit_cnt;
            self.bit_cnt += 8;
        }
        let mask = (1u32 << bits) - 1;
        let code = (self.bit_buf & mask) as u16;
        self.bit_buf >>= bits;
        self.bit_cnt -= bits;
        Some(code)
    }
}

#[allow(clippy::too_many_arguments)]
fn decode_lzw_frame(
    src: &[u8],
    pos: usize,
    min_code_size: u8,
    screen_w: usize,
    screen_h: usize,
    img_left: usize,
    img_top: usize,
    img_w: usize,
    img_h: usize,
    interlaced: bool,
    pal: &[[u8; 3]; 256],
    pal_len: usize,
    transparent_idx: Option<u8>,
    dst: &mut [u8],
) -> Result<(), ImageDecodeError> {
    const MAX_CODES: usize = 4096;
    let clear_code = 1u16 << min_code_size;
    let end_code = clear_code + 1;

    let mut prefix = [0u16; MAX_CODES];
    let mut suffix = [0u8; MAX_CODES];
    let mut stack = [0u8; MAX_CODES];

    let mut code_size = min_code_size + 1;
    let mut next_code = end_code + 1;
    let mut old_code: Option<u16> = None;
    let mut first_char = 0u8;

    let mut bs = GifBitStream::new(src, pos);
    let mut px_x = 0usize;
    let mut px_y = 0usize;
    let mut pass = 0usize;
    const INTERLACE_Y0: [usize; 4] = [0, 4, 2, 1];
    const INTERLACE_DY: [usize; 4] = [8, 8, 4, 2];

    let mut emit_index = |idx: u8| {
        if px_y >= img_h || img_w == 0 {
            return;
        }
        let ox = img_left + px_x;
        let oy = img_top + px_y;
        if ox < screen_w && oy < screen_h {
            let dp = (oy * screen_w + ox) * 4;
            if transparent_idx == Some(idx) {
                dst[dp..dp + 4].copy_from_slice(&[0, 0, 0, 0]);
            } else if usize::from(idx) < pal_len {
                let c = pal[usize::from(idx)];
                dst[dp..dp + 4].copy_from_slice(&[c[0], c[1], c[2], 0x80]);
            }
        }
        px_x += 1;
        if px_x >= img_w {
            px_x = 0;
            if !interlaced {
                px_y += 1;
            } else {
                px_y += INTERLACE_DY[pass];
                while px_y >= img_h && pass + 1 < 4 {
                    pass += 1;
                    px_y = INTERLACE_Y0[pass];
                }
            }
        }
    };

    while let Some(code) = bs.read_code(code_size) {
        if code == clear_code {
            code_size = min_code_size + 1;
            next_code = end_code + 1;
            old_code = None;
            continue;
        }
        if code == end_code {
            break;
        }
        let Some(prev) = old_code else {
            if code >= clear_code {
                return Err(ImageDecodeError::InvalidHeader);
            }
            first_char = code as u8;
            emit_index(first_char);
            old_code = Some(code);
            continue;
        };

        let mut in_code = code;
        let mut sp = 0usize;
        if code >= next_code {
            if code > next_code || sp >= MAX_CODES {
                return Err(ImageDecodeError::InvalidHeader);
            }
            stack[sp] = first_char;
            sp += 1;
            in_code = prev;
        }

        let mut steps = 0usize;
        while in_code >= clear_code {
            if usize::from(in_code) >= MAX_CODES || sp >= MAX_CODES || steps >= MAX_CODES {
                return Err(ImageDecodeError::InvalidHeader);
            }
            stack[sp] = suffix[usize::from(in_code)];
            sp += 1;
            in_code = prefix[usize::from(in_code)];
            steps += 1;
        }
        first_char = in_code as u8;
        if sp < MAX_CODES {
            stack[sp] = first_char;
            sp += 1;
        }

        while sp > 0 {
            sp -= 1;
            emit_index(stack[sp]);
        }

        if usize::from(next_code) < MAX_CODES {
            prefix[usize::from(next_code)] = prev;
            suffix[usize::from(next_code)] = first_char;
            next_code += 1;
            if next_code == (1u16 << code_size) && code_size < 12 {
                code_size += 1;
            }
        }
        old_code = Some(code);
    }

    Ok(())
}
