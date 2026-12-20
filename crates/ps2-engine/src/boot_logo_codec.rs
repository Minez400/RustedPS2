//! Pure `#![no_std]` codec for compact `"RPLG"` (`PSMT4`/`PSMT8` PackBits-RLE) boot logos.

use ps2_formats::PixelStorageMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RplgHeader {
    pub width: u16,
    pub height: u16,
    pub bg_r: u8,
    pub bg_g: u8,
    pub bg_b: u8,
    pub bpp: u8,
}

impl RplgHeader {
    pub const HEADER_SIZE: usize = 12;

    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < Self::HEADER_SIZE || &bytes[0..4] != b"RPLG" {
            return None;
        }
        let width = u16::from_le_bytes([bytes[4], bytes[5]]);
        let height = u16::from_le_bytes([bytes[6], bytes[7]]);
        if width == 0 || height == 0 || width > 512 || height > 512 {
            return None;
        }
        let bpp = match bytes[11] {
            0 | 8 => 8,
            4 => 4,
            _ => return None,
        };
        if bpp == 4 && (width & 1) != 0 {
            return None;
        }
        let hdr = Self {
            width,
            height,
            bg_r: bytes[8],
            bg_g: bytes[9],
            bg_b: bytes[10],
            bpp,
        };
        if bytes.len() < hdr.header_and_clut_size() {
            return None;
        }
        Some(hdr)
    }

    #[inline]
    pub const fn psm(&self) -> PixelStorageMode {
        if self.bpp == 4 {
            PixelStorageMode::Psmt4
        } else {
            PixelStorageMode::Psmt8
        }
    }

    #[inline]
    pub const fn clut_entries(&self) -> usize {
        if self.bpp == 4 {
            16
        } else {
            256
        }
    }

    #[inline]
    pub const fn clut_byte_len(&self) -> usize {
        self.clut_entries() * 4
    }

    #[inline]
    pub const fn header_and_clut_size(&self) -> usize {
        Self::HEADER_SIZE + self.clut_byte_len()
    }

    #[inline]
    pub const fn row_bytes(&self) -> usize {
        if self.bpp == 4 {
            (self.width as usize) / 2
        } else {
            self.width as usize
        }
    }

    #[inline]
    pub const fn raw_pixel_bytes(&self) -> usize {
        self.row_bytes() * (self.height as usize)
    }
}

/// Streaming zero-allocation PackBits-style RLE decoder yielding chunks of packed pixel bytes.
pub struct RleStripDecoder<'a> {
    stream: &'a [u8],
    pos: usize,
    lit_left: usize,
    rep_left: usize,
    rep_val: u8,
}

impl<'a> RleStripDecoder<'a> {
    pub const fn new(stream: &'a [u8]) -> Self {
        Self {
            stream,
            pos: 0,
            lit_left: 0,
            rep_left: 0,
            rep_val: 0,
        }
    }

    /// Fills `dst` completely with decoded bytes, returning `false` if stream ended early.
    pub fn fill(&mut self, dst: &mut [u8]) -> bool {
        let mut out_i = 0usize;
        while out_i < dst.len() {
            if self.rep_left > 0 {
                let take = (dst.len() - out_i).min(self.rep_left);
                dst[out_i..out_i + take].fill(self.rep_val);
                out_i += take;
                self.rep_left -= take;
            } else if self.lit_left > 0 {
                let take = (dst.len() - out_i).min(self.lit_left);
                if self.pos + take > self.stream.len() {
                    return false;
                }
                dst[out_i..out_i + take].copy_from_slice(&self.stream[self.pos..self.pos + take]);
                self.pos += take;
                out_i += take;
                self.lit_left -= take;
            } else {
                if self.pos >= self.stream.len() {
                    return false;
                }
                let ctrl = self.stream[self.pos];
                self.pos += 1;
                if ctrl >= 0x80 {
                    if self.pos >= self.stream.len() {
                        return false;
                    }
                    self.rep_val = self.stream[self.pos];
                    self.pos += 1;
                    self.rep_left = usize::from(ctrl - 0x80) + 2;
                } else {
                    self.lit_left = usize::from(ctrl) + 1;
                }
            }
        }
        true
    }
}

/// Decodes a complete `RPLG` blob into its linear RGBA CLUT (`64` B for `PSMT4`, `1024` B for `PSMT8`)
/// and packed pixel bytes (`width * height / 2` for `PSMT4`, `width * height` for `PSMT8`).
pub fn decode_boot_logo_rplg(
    rplg: &[u8],
    out_clut: &mut [u8],
    out_pixels: &mut [u8],
) -> Option<RplgHeader> {
    let hdr = RplgHeader::parse(rplg)?;
    let clut_len = hdr.clut_byte_len();
    let total_bytes = hdr.raw_pixel_bytes();
    if out_clut.len() < clut_len || out_pixels.len() < total_bytes {
        return None;
    }
    let data_off = hdr.header_and_clut_size();
    out_clut[..clut_len].copy_from_slice(&rplg[RplgHeader::HEADER_SIZE..data_off]);
    let mut dec = RleStripDecoder::new(&rplg[data_off..]);
    if !dec.fill(&mut out_pixels[..total_bytes]) {
        return None;
    }
    Some(hdr)
}
