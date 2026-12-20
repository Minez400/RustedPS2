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

    /// Returns a copy with GS alpha (`0..=0x80`, clamped).
    #[inline]
    pub const fn with_alpha(self, a: u8) -> Self {
        let clamped = if a > 0x80 { 0x80 } else { a };
        Self::new(self.r, self.g, self.b, clamped)
    }

    /// Returns a copy with normalized opacity (`0.0..=1.0` -> GS alpha `0..=0x80`).
    #[inline]
    pub fn with_alpha_f32(self, alpha: f32) -> Self {
        let gs_a = (alpha.clamp(0.0, 1.0) * 128.0 + 0.5) as u8;
        Self::new(self.r, self.g, self.b, gs_a.min(0x80))
    }

    /// Scales RGB channels by `factor` (`>= 0.0`, clamped to `0..=255`), preserving GS alpha.
    #[inline]
    pub fn scale_rgb(self, factor: f32) -> Self {
        let f = factor.max(0.0);
        Self::new(
            ((self.r as f32) * f + 0.5).clamp(0.0, 255.0) as u8,
            ((self.g as f32) * f + 0.5).clamp(0.0, 255.0) as u8,
            ((self.b as f32) * f + 0.5).clamp(0.0, 255.0) as u8,
            self.a,
        )
    }

    /// Brightens (`delta > 0`, toward white) or darkens (`delta < 0`, toward black) RGB channels.
    #[inline]
    pub fn brighten(self, delta: f32) -> Self {
        let d = delta.clamp(-1.0, 1.0);
        if d >= 0.0 {
            self.lerp(Self::new(255, 255, 255, self.a), d)
        } else {
            self.lerp(Self::new(0, 0, 0, self.a), -d)
        }
    }

    /// Converts RGB channels from `0..=255` into normalized `0.0..=1.0` floats.
    #[inline]
    pub fn to_rgb_f32(self) -> [f32; 3] {
        const INV_255: f32 = 1.0 / 255.0;
        [
            self.r as f32 * INV_255,
            self.g as f32 * INV_255,
            self.b as f32 * INV_255,
        ]
    }

    /// Converts sRGB `0..=255` RGB into PS2 GS `Modulate` texture tint (`0..=128`), keeping alpha.
    /// Bit-identical to `((c * 128 + 127) / 255)` for all `c in 0..=255`, avoiding 3× R5900 `DIVU`.
    #[inline]
    pub const fn to_tint(self) -> Self {
        Self::new(
            ((self.r as u16 + 1) >> 1) as u8,
            ((self.g as u16 + 1) >> 1) as u8,
            ((self.b as u16 + 1) >> 1) as u8,
            self.a,
        )
    }

    /// Linearly interpolates between `self` and `other` (`t` clamped to `0.0..=1.0`).
    #[inline]
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let w = (t.clamp(0.0, 1.0) * 256.0 + 0.5) as u16;
        let inv = 256u16.saturating_sub(w);
        let mix = |u: u8, v: u8| -> u8 { ((u as u16 * inv + v as u16 * w + 128) >> 8) as u8 };
        Self::new(
            mix(self.r, other.r),
            mix(self.g, other.g),
            mix(self.b, other.b),
            mix(self.a, other.a),
        )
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
