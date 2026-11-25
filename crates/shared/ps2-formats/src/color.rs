/// Graphics Synthesizer Pixel Storage Mode (PSM) codes (verified against ps2tek / ps2sdk).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelStorageMode {
    /// 32-bit RGBA8888 (`PSMCT32`).
    Psmct32 = 0x00,
    /// 24-bit RGB888 (`PSMCT24`).
    Psmct24 = 0x01,
    /// 16-bit RGBA5551 (`PSMCT16`).
    Psmct16 = 0x02,
    /// 16-bit RGBA5551 swizzled layout (`PSMCT16S`).
    Psmct16s = 0x0A,
    /// 8-bit indexed CLUT texture (`PSMT8`).
    Psmt8 = 0x13,
    /// 4-bit indexed CLUT texture (`PSMT4`).
    Psmt4 = 0x14,
    /// 24-bit Z-Buffer (`PSMZ24`).
    Psmz24 = 0x31,
    /// 16-bit Z-Buffer swizzled (`PSMZ16S`).
    Psmz16s = 0x3A,
}

impl PixelStorageMode {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0x00 => Some(Self::Psmct32),
            0x01 => Some(Self::Psmct24),
            0x02 => Some(Self::Psmct16),
            0x0A => Some(Self::Psmct16s),
            0x13 => Some(Self::Psmt8),
            0x14 => Some(Self::Psmt4),
            0x31 => Some(Self::Psmz24),
            0x3A => Some(Self::Psmz16s),
            _ => None,
        }
    }

    #[inline]
    pub const fn as_u64(self) -> u64 {
        self as u8 as u64
    }
}

/// 8-bit-per-channel RGBA color matching PlayStation 2 GS RGBAQ/BGCOLOR byte order.
/// Note: on GS, `0x80` represents opaque 1.0 alpha in standard blending equations.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgba32 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba32 {
    pub const BLACK: Self = Self::new(0, 0, 0, 0x80);
    pub const WHITE: Self = Self::new(255, 255, 255, 0x80);

    #[inline]
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Encodes for GS privileged register `BGCOLOR` (`0x1200_00E0`): R[7:0] | G[15:8] | B[23:16].
    #[inline]
    pub const fn to_gs_bgcolor(self) -> u64 {
        (self.r as u64) | ((self.g as u64) << 8) | ((self.b as u64) << 16)
    }

    /// Encodes for GS general register `RGBAQ` (`0x01`): R|G|B|A in low 32 bits, `q` f32 bits in high 32 bits.
    #[inline]
    pub fn to_gs_rgbaq(self, q: f32) -> u64 {
        let low = (self.r as u64)
            | ((self.g as u64) << 8)
            | ((self.b as u64) << 16)
            | ((self.a as u64) << 24);
        let high = (q.to_bits() as u64) << 32;
        low | high
    }
}
