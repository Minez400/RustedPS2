//! Zero-copy binary PlayStation 2 font format (`.ps2font`, magic `P2FN`).
//!
//! Layout (16-byte DMA aligned):
//! `[Ps2FontHeader (16B)] [Ps2GlyphMetric * glyph_count (24B each, sorted by codepoint)]`
//! `[0..15B zero padding to 16B] [Embedded .ps2tex atlas payload]`.

use crate::header::{FormatError, FORMAT_VERSION};

pub const MAGIC_PS2FONT: [u8; 4] = *b"P2FN";

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ps2FontHeader {
    pub magic: [u8; 4],
    pub version: u16,
    pub glyph_count: u16,
    pub pixel_height: u16,
    pub line_height: u16,
    pub ascent: i16,
    pub flags: u16,
}

impl Ps2FontHeader {
    pub const SIZE: usize = 16;

    pub const fn new(glyph_count: u16, pixel_height: u16, line_height: u16, ascent: i16) -> Self {
        Self {
            magic: MAGIC_PS2FONT,
            version: FORMAT_VERSION,
            glyph_count,
            pixel_height,
            line_height,
            ascent,
            flags: 0,
        }
    }

    pub fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[0..4].copy_from_slice(&self.magic);
        out[4..6].copy_from_slice(&self.version.to_le_bytes());
        out[6..8].copy_from_slice(&self.glyph_count.to_le_bytes());
        out[8..10].copy_from_slice(&self.pixel_height.to_le_bytes());
        out[10..12].copy_from_slice(&self.line_height.to_le_bytes());
        out[12..14].copy_from_slice(&self.ascent.to_le_bytes());
        out[14..16].copy_from_slice(&self.flags.to_le_bytes());
        out
    }

    pub fn from_le_bytes(buf: &[u8]) -> Result<Self, FormatError> {
        if buf.len() < Self::SIZE {
            return Err(FormatError::BufferTooShort {
                expected: Self::SIZE,
                found: buf.len(),
            });
        }
        if buf[0..4] != MAGIC_PS2FONT {
            return Err(FormatError::InvalidMagic);
        }
        let version = u16::from_le_bytes([buf[4], buf[5]]);
        if version != FORMAT_VERSION {
            return Err(FormatError::UnsupportedVersion {
                found: version,
                expected: FORMAT_VERSION,
            });
        }
        Ok(Self {
            magic: MAGIC_PS2FONT,
            version,
            glyph_count: u16::from_le_bytes([buf[6], buf[7]]),
            pixel_height: u16::from_le_bytes([buf[8], buf[9]]),
            line_height: u16::from_le_bytes([buf[10], buf[11]]),
            ascent: i16::from_le_bytes([buf[12], buf[13]]),
            flags: u16::from_le_bytes([buf[14], buf[15]]),
        })
    }
}

/// 24-byte glyph entry storing atlas texel coordinates and baseline typography metrics.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ps2GlyphMetric {
    pub codepoint: u32,
    pub u0: u16,
    pub v0: u16,
    pub u1: u16,
    pub v1: u16,
    pub width: u16,
    pub height: u16,
    pub bearing_x: i16,
    /// Offset from baseline to bottom edge of glyph bitmap (`fontdue::Metrics::ymin`).
    pub bearing_y: i16,
    pub advance_x: u16,
    pub reserved: u16,
}

impl Ps2GlyphMetric {
    pub const SIZE: usize = 24;

    pub fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[0..4].copy_from_slice(&self.codepoint.to_le_bytes());
        out[4..6].copy_from_slice(&self.u0.to_le_bytes());
        out[6..8].copy_from_slice(&self.v0.to_le_bytes());
        out[8..10].copy_from_slice(&self.u1.to_le_bytes());
        out[10..12].copy_from_slice(&self.v1.to_le_bytes());
        out[12..14].copy_from_slice(&self.width.to_le_bytes());
        out[14..16].copy_from_slice(&self.height.to_le_bytes());
        out[16..18].copy_from_slice(&self.bearing_x.to_le_bytes());
        out[18..20].copy_from_slice(&self.bearing_y.to_le_bytes());
        out[20..22].copy_from_slice(&self.advance_x.to_le_bytes());
        out[22..24].copy_from_slice(&self.reserved.to_le_bytes());
        out
    }

    pub fn from_le_bytes(buf: &[u8]) -> Result<Self, FormatError> {
        if buf.len() < Self::SIZE {
            return Err(FormatError::BufferTooShort {
                expected: Self::SIZE,
                found: buf.len(),
            });
        }
        let u16_at = |o: usize| u16::from_le_bytes([buf[o], buf[o + 1]]);
        let i16_at = |o: usize| i16::from_le_bytes([buf[o], buf[o + 1]]);
        Ok(Self {
            codepoint: u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]),
            u0: u16_at(4),
            v0: u16_at(6),
            u1: u16_at(8),
            v1: u16_at(10),
            width: u16_at(12),
            height: u16_at(14),
            bearing_x: i16_at(16),
            bearing_y: i16_at(18),
            advance_x: u16_at(20),
            reserved: u16_at(22),
        })
    }
}

/// Zero-allocation parsed view over a serialized `.ps2font` payload.
#[derive(Clone, Copy, Debug)]
pub struct Ps2FontView<'a> {
    pub header: Ps2FontHeader,
    table_bytes: &'a [u8],
    tex_bytes: &'a [u8],
}

impl<'a> Ps2FontView<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, FormatError> {
        let header = Ps2FontHeader::from_le_bytes(bytes)?;
        let table_bytes_len = (header.glyph_count as usize) * Ps2GlyphMetric::SIZE;
        let table_end = Ps2FontHeader::SIZE + table_bytes_len;
        let tex_offset = table_end.next_multiple_of(16);
        if bytes.len() < tex_offset {
            return Err(FormatError::BufferTooShort {
                expected: tex_offset,
                found: bytes.len(),
            });
        }
        Ok(Self {
            header,
            table_bytes: &bytes[Ps2FontHeader::SIZE..table_end],
            tex_bytes: &bytes[tex_offset..],
        })
    }

    #[inline]
    pub fn tex_bytes(&self) -> &'a [u8] {
        self.tex_bytes
    }

    /// Reads glyph metric at slot `idx`.
    pub fn glyph_at(&self, idx: usize) -> Option<Ps2GlyphMetric> {
        let start = idx.checked_mul(Ps2GlyphMetric::SIZE)?;
        let slice = self.table_bytes.get(start..start + Ps2GlyphMetric::SIZE)?;
        Ps2GlyphMetric::from_le_bytes(slice).ok()
    }

    /// Looks up `ch` with an O(1) direct-indexed fast path for contiguous printable ASCII (`0x20..=0x7E`),
    /// falling back to `O(log N)` binary search for accented/Unicode glyphs or subset fonts.
    pub fn find_glyph(&self, ch: char) -> Option<Ps2GlyphMetric> {
        let target = ch as u32;
        if (0x20..=0x7E).contains(&target) {
            let idx = (target - 0x20) as usize;
            if idx < self.header.glyph_count as usize {
                let off = idx * Ps2GlyphMetric::SIZE;
                if let Some(cp_bytes) = self.table_bytes.get(off..off + 4) {
                    let cp = u32::from_le_bytes([cp_bytes[0], cp_bytes[1], cp_bytes[2], cp_bytes[3]]);
                    if cp == target {
                        return self.glyph_at(idx);
                    }
                }
            }
        }
        let mut lo = 0usize;
        let mut hi = self.header.glyph_count as usize;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let off = mid.checked_mul(Ps2GlyphMetric::SIZE)?;
            let cp_bytes = self.table_bytes.get(off..off + 4)?;
            let cp = u32::from_le_bytes([cp_bytes[0], cp_bytes[1], cp_bytes[2], cp_bytes[3]]);
            if cp == target {
                return self.glyph_at(mid);
            } else if cp < target {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        None
    }
}
