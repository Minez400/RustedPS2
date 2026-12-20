//! Graphics Synthesizer General Registers (programmed via GIF `A+D` packets).
//! Bitfields verified against `ps2sdk/common/include/gs_gp.h` and `ps2tek`.

use ps2_formats::PixelStorageMode;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GsReg {
    Prim = 0x00,
    Rgbaq = 0x01,
    St = 0x02,
    Uv = 0x03,
    Xyzf2 = 0x04,
    Xyz2 = 0x05,
    Tex0_1 = 0x06,
    Clamp1 = 0x08,
    Xyz3 = 0x0D,
    Tex1_1 = 0x14,
    Xyoffset1 = 0x18,
    Prmodecont = 0x1A,
    Texa = 0x3B,
    Fogcol = 0x3D,
    Texflush = 0x3F,
    Scissor1 = 0x40,
    Alpha1 = 0x42,
    Dimx = 0x44,
    Dthe = 0x45,
    Colclamp = 0x46,
    Test1 = 0x47,
    Frame1 = 0x4C,
    Zbuf1 = 0x4E,
    Bitbltbuf = 0x50,
    Trxpos = 0x51,
    Trxreg = 0x52,
    Trxdir = 0x53,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GsPrimType {
    Point = 0,
    Line = 1,
    LineStrip = 2,
    Triangle = 3,
    TriangleStrip = 4,
    TriangleFan = 5,
    Sprite = 6,
}

/// Converts a floating-point coordinate + GS primitive origin offset into 12.4 fixed-point `u16`.
#[inline]
pub fn coord_to_gs_fixed4(coord: f32, origin: f32) -> u16 {
    let val = (coord + origin) * 16.0;
    if val <= 0.0 {
        0
    } else if val >= 65535.0 {
        65535
    } else {
        val as u16
    }
}

/// Encodes GS `DIMX` (`0x44`) 4x4 signed 3-bit (`-4..=3`) dither matrix register.
#[inline]
pub const fn encode_dimx(m: [[i8; 4]; 4]) -> u64 {
    let mut out = 0u64;
    let mut r = 0usize;
    while r < 4 {
        let mut c = 0usize;
        while c < 4 {
            let nibble = ((m[r][c] as u8) & 0x07) as u64;
            out |= nibble << ((r * 16) + (c * 4));
            c += 1;
        }
        r += 1;
    }
    out
}

/// Standard PlayStation 2 SDK 4x4 Bayer dither matrix for `PSMCT16`/`PSMCT16S` framebuffers.
pub const DIMX_BAYER_4X4: u64 = encode_dimx([
    [-4, 2, -3, 3],
    [0, -2, 1, -1],
    [-3, 3, -4, 2],
    [1, -1, 0, -2],
]);

/// Encodes `TEXA` (`0x3B`): `TA0[0..7] | AEM[15] | TA1[32..39]` (alpha expansion for `PSMCT16`/`PSMCT24`).
#[inline]
pub const fn encode_texa(ta0: u8, aem: bool, ta1: u8) -> u64 {
    (ta0 as u64) | ((aem as u64) << 15) | ((ta1 as u64) << 32)
}

/// Encodes `FRAME_1`/`FRAME_2` (`0x4C`/`0x4D`): `FBP[0..8] | FBW[16..21] | PSM[24..29] | FBMSK[32..63]`.
#[inline]
pub const fn encode_frame(fbp: u16, fbw_in_64px: u8, psm: PixelStorageMode, fbmsk: u32) -> u64 {
    ((fbp as u64) & 0x1FF)
        | (((fbw_in_64px as u64) & 0x3F) << 16)
        | ((psm.as_u64() & 0x3F) << 24)
        | ((fbmsk as u64) << 32)
}

/// Encodes `ZBUF_1`/`ZBUF_2` (`0x4E`/`0x4F`): `ZBP[0..8] | PSM[24..27] | ZMSK[32]`.
#[inline]
pub const fn encode_zbuf(zbp: u16, psm: PixelStorageMode, zmsk: bool) -> u64 {
    ((zbp as u64) & 0x1FF) | ((psm.as_u64() & 0xF) << 24) | ((zmsk as u64) << 32)
}

/// Encodes `XYOFFSET_1`/`XYOFFSET_2` (`0x18`/`0x19`): `OFX[0..15] | OFY[32..47]` (12.4 fixed-point).
#[inline]
pub const fn encode_xyoffset(ofx: u16, ofy: u16) -> u64 {
    (ofx as u64) | ((ofy as u64) << 32)
}

/// Encodes `SCISSOR_1`/`SCISSOR_2` (`0x40`/`0x41`): `SCAX0[0..10] | SCAX1[16..26] | SCAY0[32..42] | SCAY1[48..58]`.
#[inline]
pub const fn encode_scissor(x0: u16, x1: u16, y0: u16, y1: u16) -> u64 {
    ((x0 as u64) & 0x7FF)
        | (((x1 as u64) & 0x7FF) << 16)
        | (((y0 as u64) & 0x7FF) << 32)
        | (((y1 as u64) & 0x7FF) << 48)
}

/// GS `TEST.ATST` alpha test comparison modes (verified against `ps2tek` / `ps2sdk`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlphaTestMethod {
    Never = 0,
    Always = 1,
    Less = 2,
    Lequal = 3,
    Equal = 4,
    Gequal = 5,
    Greater = 6,
    NotEqual = 7,
}

/// GS `TEST.AFAIL` action when alpha test fails.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlphaFailMethod {
    Keep = 0,
    FbOnly = 1,
    ZbOnly = 2,
    RgbOnly = 3,
}

/// GS `TEST.ZTST` depth test comparison modes.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepthTestMethod {
    Never = 0,
    Always = 1,
    Gequal = 2,
    Greater = 3,
}

/// Configuration for GS `TEST_1`/`TEST_2` (`0x47`/`0x48`) pixel test register.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GsTestConfig {
    pub alpha_test_enable: bool,
    pub alpha_test_method: u8,
    pub alpha_ref: u8,
    pub alpha_fail_method: u8,
    pub dest_alpha_test_enable: bool,
    pub dest_alpha_test_mode: bool,
    pub depth_test_enable: bool,
    pub depth_test_method: u8,
}

impl GsTestConfig {
    /// Depth test enabled with `ALWAYS` (`1`), alpha test disabled.
    pub const DEPTH_ALWAYS: Self = Self {
        alpha_test_enable: false,
        alpha_test_method: AlphaTestMethod::Never as u8,
        alpha_ref: 0,
        alpha_fail_method: AlphaFailMethod::Keep as u8,
        dest_alpha_test_enable: false,
        dest_alpha_test_mode: false,
        depth_test_enable: true,
        depth_test_method: DepthTestMethod::Always as u8,
    };

    /// Alpha cutout (`A > ref_alpha`) keeping depth test `ALWAYS` (ideal for crisp HUD text/sprites).
    pub const fn alpha_greater(alpha_ref: u8) -> Self {
        Self {
            alpha_test_enable: true,
            alpha_test_method: AlphaTestMethod::Greater as u8,
            alpha_ref,
            alpha_fail_method: AlphaFailMethod::Keep as u8,
            dest_alpha_test_enable: false,
            dest_alpha_test_mode: false,
            depth_test_enable: true,
            depth_test_method: DepthTestMethod::Always as u8,
        }
    }

    #[inline]
    pub const fn encode(self) -> u64 {
        (self.alpha_test_enable as u64)
            | (((self.alpha_test_method as u64) & 0x7) << 1)
            | ((self.alpha_ref as u64) << 4)
            | (((self.alpha_fail_method as u64) & 0x3) << 12)
            | ((self.dest_alpha_test_enable as u64) << 14)
            | ((self.dest_alpha_test_mode as u64) << 15)
            | ((self.depth_test_enable as u64) << 16)
            | (((self.depth_test_method as u64) & 0x3) << 17)
    }
}

/// Configuration for GS `PRIM` (`0x00`) primitive drawing register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GsPrimConfig {
    pub prim: GsPrimType,
    pub gouraud: bool,
    pub textured: bool,
    pub fog: bool,
    pub alpha_blend: bool,
    pub antialias: bool,
    pub use_uv: bool,
    pub context2: bool,
    pub fix_fragment: bool,
}

impl GsPrimConfig {
    pub const fn flat(prim: GsPrimType) -> Self {
        Self {
            prim,
            gouraud: false,
            textured: false,
            fog: false,
            alpha_blend: false,
            antialias: false,
            use_uv: false,
            context2: false,
            fix_fragment: false,
        }
    }

    pub const fn gouraud(prim: GsPrimType) -> Self {
        Self {
            gouraud: true,
            ..Self::flat(prim)
        }
    }

    #[inline]
    pub const fn encode(self) -> u64 {
        ((self.prim as u64) & 0x7)
            | ((self.gouraud as u64) << 3)
            | ((self.textured as u64) << 4)
            | ((self.fog as u64) << 5)
            | ((self.alpha_blend as u64) << 6)
            | ((self.antialias as u64) << 7)
            | ((self.use_uv as u64) << 8)
            | ((self.context2 as u64) << 9)
            | ((self.fix_fragment as u64) << 10)
    }
}

/// Encodes `XYZ2` (`0x05`): `X[0..15] | Y[16..31] | Z[32..63]` (triggers drawing kick).
#[inline]
pub const fn encode_xyz2(x_fixed4: u16, y_fixed4: u16, z: u32) -> u64 {
    (x_fixed4 as u64) | ((y_fixed4 as u64) << 16) | ((z as u64) << 32)
}

/// Encodes `XYZF2` (`0x04`): `X[0..15] | Y[16..31] | Z[32..55] (24-bit) | F[56..63]` (fog factor: `255`=near, `0`=full fog).
#[inline]
pub const fn encode_xyzf2(x_fixed4: u16, y_fixed4: u16, z_24bit: u32, fog: u8) -> u64 {
    (x_fixed4 as u64)
        | ((y_fixed4 as u64) << 16)
        | (((z_24bit as u64) & 0x00FF_FFFF) << 32)
        | ((fog as u64) << 56)
}

/// Encodes `FOGCOL` (`0x3D`): `FCR[0..7] | FCG[8..15] | FCB[16..23]`.
#[inline]
pub const fn encode_fogcol(r: u8, g: u8, b: u8) -> u64 {
    (r as u64) | ((g as u64) << 8) | ((b as u64) << 16)
}
