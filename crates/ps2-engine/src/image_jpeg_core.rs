//! Shared zero-allocation `#![no_std]` JPEG primitives: Huffman tables with 8-bit fast LUT,
//! bit reader, and `DQT`/`DHT` marker parsers.

use crate::image_decode::ImageDecodeError;
pub(crate) use crate::image_jpeg_idct::{choose_scale_shift, idct_scaled, write_mcu_scaled};

pub(crate) const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

#[derive(Clone, Copy)]
pub(crate) struct JpegHuffTable {
    pub counts: [u8; 16],
    pub symbols: [u8; 256],
    pub min_code: [i32; 17],
    pub max_code: [i32; 17],
    pub val_ptr: [u16; 17],
    pub fast_sym: [u8; 256],
    pub fast_len: [u8; 256],
    pub valid: bool,
}

impl JpegHuffTable {
    pub const EMPTY: Self = Self {
        counts: [0; 16],
        symbols: [0; 256],
        min_code: [0; 17],
        max_code: [-1; 17],
        val_ptr: [0; 17],
        fast_sym: [0; 256],
        fast_len: [0; 256],
        valid: false,
    };

    pub fn build(&mut self) {
        self.fast_len.fill(0);
        let mut code = 0i32;
        let mut idx = 0u16;
        for bits in 1..=16usize {
            let cnt = u16::from(self.counts[bits - 1]);
            if cnt == 0 {
                self.max_code[bits] = -1;
            } else {
                self.val_ptr[bits] = idx;
                self.min_code[bits] = code;
                self.max_code[bits] = code + i32::from(cnt) - 1;
                if bits <= 8 {
                    let shift = 8 - bits;
                    let fill_n = 1usize << shift;
                    for k in 0..usize::from(cnt) {
                        let sym = self.symbols[(usize::from(idx) + k).min(255)];
                        let prefix = ((code + k as i32) as usize) << shift;
                        for j in 0..fill_n {
                            let entry = prefix + j;
                            if entry < 256 {
                                self.fast_sym[entry] = sym;
                                self.fast_len[entry] = bits as u8;
                            }
                        }
                    }
                }
                idx = idx.saturating_add(cnt);
                code += i32::from(cnt);
            }
            code <<= 1;
        }
        self.valid = true;
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Component {
    pub id: u8,
    pub h_samp: u8,
    pub v_samp: u8,
    pub q_idx: u8,
    pub dc_tbl: u8,
    pub ac_tbl: u8,
    pub dc_pred: i32,
}

impl Component {
    pub const EMPTY: Self = Self {
        id: 0,
        h_samp: 1,
        v_samp: 1,
        q_idx: 0,
        dc_tbl: 0,
        ac_tbl: 0,
        dc_pred: 0,
    };
}

pub(crate) struct JpegBitReader<'a> {
    pub data: &'a [u8],
    pub pos: usize,
    pub bit_buf: u32,
    pub bit_cnt: u8,
}

impl<'a> JpegBitReader<'a> {
    pub const fn new(data: &'a [u8], pos: usize) -> Self {
        Self {
            data,
            pos,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    pub fn refill(&mut self) {
        while self.bit_cnt <= 24 && self.pos < self.data.len() {
            let b = self.data[self.pos];
            self.pos += 1;
            if b == 0xFF {
                if self.pos < self.data.len() && self.data[self.pos] == 0x00 {
                    self.pos += 1;
                } else {
                    self.pos -= 1;
                    break;
                }
            }
            self.bit_buf = (self.bit_buf << 8) | u32::from(b);
            self.bit_cnt += 8;
        }
    }

    #[inline]
    pub fn read_bit(&mut self) -> Result<i32, ImageDecodeError> {
        if self.bit_cnt == 0 {
            self.refill();
            if self.bit_cnt == 0 {
                return Err(ImageDecodeError::InvalidHeader);
            }
        }
        self.bit_cnt -= 1;
        Ok(((self.bit_buf >> self.bit_cnt) & 1) as i32)
    }

    #[inline]
    pub fn read_bits(&mut self, n: u8) -> Result<i32, ImageDecodeError> {
        if n == 0 {
            return Ok(0);
        }
        if self.bit_cnt < n {
            self.refill();
            if self.bit_cnt < n {
                return Err(ImageDecodeError::InvalidHeader);
            }
        }
        self.bit_cnt -= n;
        let mask = (1u32 << n) - 1;
        Ok(((self.bit_buf >> self.bit_cnt) & mask) as i32)
    }

    #[inline]
    pub fn decode_huff(&mut self, tbl: &JpegHuffTable) -> Result<u8, ImageDecodeError> {
        if !tbl.valid {
            return Err(ImageDecodeError::InvalidHeader);
        }
        if self.bit_cnt < 8 {
            self.refill();
        }
        if self.bit_cnt >= 8 {
            let peek = ((self.bit_buf >> (self.bit_cnt - 8)) & 0xFF) as usize;
            let flen = tbl.fast_len[peek];
            if flen > 0 {
                self.bit_cnt -= flen;
                return Ok(tbl.fast_sym[peek]);
            }
        }
        let mut code = 0i32;
        for bits in 1..=16usize {
            code = (code << 1) | self.read_bit()?;
            if tbl.max_code[bits] >= 0 && code <= tbl.max_code[bits] {
                let idx = usize::from(tbl.val_ptr[bits]) + (code - tbl.min_code[bits]) as usize;
                return tbl
                    .symbols
                    .get(idx)
                    .copied()
                    .ok_or(ImageDecodeError::InvalidHeader);
            }
        }
        Err(ImageDecodeError::InvalidHeader)
    }

    pub fn align_and_skip_rst(&mut self) {
        self.bit_buf = 0;
        self.bit_cnt = 0;
        while self.pos + 1 < self.data.len() {
            if self.data[self.pos] == 0xFF {
                let m = self.data[self.pos + 1];
                if (0xD0..=0xD7).contains(&m) {
                    self.pos += 2;
                    break;
                } else if m == 0xFF {
                    self.pos += 1;
                } else {
                    break;
                }
            } else {
                self.pos += 1;
            }
        }
    }

    /// Advances `pos` past any remaining entropy-coded bytes until the next non-stuffed `0xFF` marker.
    pub fn skip_to_next_marker(&mut self) -> usize {
        self.bit_buf = 0;
        self.bit_cnt = 0;
        while self.pos + 1 < self.data.len() {
            if self.data[self.pos] == 0xFF {
                let m = self.data[self.pos + 1];
                if m == 0x00 || (0xD0..=0xD7).contains(&m) {
                    self.pos += 2;
                } else if m == 0xFF {
                    self.pos += 1;
                } else {
                    break;
                }
            } else {
                self.pos += 1;
            }
        }
        self.pos
    }
}

#[inline]
pub(crate) fn extend_sign(val: i32, bits: u8) -> i32 {
    if bits == 0 {
        return 0;
    }
    let threshold = 1 << (bits - 1);
    if val < threshold {
        val - ((1 << bits) - 1)
    } else {
        val
    }
}

pub(crate) fn parse_dqt(seg: &[u8], qtables: &mut [[u16; 64]; 4]) -> Result<(), ImageDecodeError> {
    let mut p = 0usize;
    while p < seg.len() {
        let info = seg[p];
        p += 1;
        let prec = info >> 4;
        let id = usize::from(info & 0x0F);
        if id >= 4 || prec > 1 {
            return Err(ImageDecodeError::UnsupportedFormat);
        }
        let elem = if prec == 0 { 1 } else { 2 };
        if p + 64 * elem > seg.len() {
            return Err(ImageDecodeError::InvalidHeader);
        }
        for i in 0..64 {
            qtables[id][i] = if prec == 0 {
                u16::from(seg[p + i])
            } else {
                u16::from_be_bytes([seg[p + i * 2], seg[p + i * 2 + 1]])
            };
        }
        p += 64 * elem;
    }
    Ok(())
}

pub(crate) fn parse_dht(
    seg: &[u8],
    dc_tables: &mut [JpegHuffTable; 4],
    ac_tables: &mut [JpegHuffTable; 4],
) -> Result<(), ImageDecodeError> {
    let mut p = 0usize;
    while p < seg.len() {
        if p + 17 > seg.len() {
            return Err(ImageDecodeError::InvalidHeader);
        }
        let info = seg[p];
        let tc = info >> 4;
        let th = usize::from(info & 0x0F);
        if tc > 1 || th >= 4 {
            return Err(ImageDecodeError::InvalidHeader);
        }
        let tbl = if tc == 0 {
            &mut dc_tables[th]
        } else {
            &mut ac_tables[th]
        };
        let mut total = 0usize;
        for i in 0..16 {
            tbl.counts[i] = seg[p + 1 + i];
            total += usize::from(tbl.counts[i]);
        }
        p += 17;
        if total > 256 || p + total > seg.len() {
            return Err(ImageDecodeError::InvalidHeader);
        }
        tbl.symbols[..total].copy_from_slice(&seg[p..p + total]);
        tbl.build();
        p += total;
    }
    Ok(())
}
