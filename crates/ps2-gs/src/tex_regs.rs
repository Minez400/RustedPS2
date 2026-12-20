//! Graphics Synthesizer texture, CLUT, image-transfer (`BITBLTBUF`/`TRX*`), and alpha-blend registers.
//! Every bit offset verified against `ps2sdk/common/include/gs_gp.h` and `ps2tek`.

use ps2_dma::chain::{DmaChainBuilder, DmaError};
use ps2_formats::{PixelStorageMode, Qword};
use ps2_hal::gif::{GifMode, GifTag};
use ps2_hal::gs_regs::GsReg;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TexFunction {
    Modulate = 0,
    Decal = 1,
    Highlight = 2,
    Highlight2 = 3,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClampMode {
    Repeat = 0,
    Clamp = 1,
    RegionClamp = 2,
    RegionRepeat = 3,
}

/// Encodes `BITBLTBUF` (`0x50`):
/// `SBP[0..13] | SBW[16..21] | SPSM[24..29] | DBP[32..45] | DBW[48..53] | DPSM[56..61]`.
#[inline]
pub const fn encode_bitbltbuf(
    sbp: u16,
    sbw: u8,
    spsm: PixelStorageMode,
    dbp: u16,
    dbw: u8,
    dpsm: PixelStorageMode,
) -> u64 {
    ((sbp as u64) & 0x3FFF)
        | (((sbw as u64) & 0x3F) << 16)
        | ((spsm.as_u64() & 0x3F) << 24)
        | (((dbp as u64) & 0x3FFF) << 32)
        | (((dbw as u64) & 0x3F) << 48)
        | ((dpsm.as_u64() & 0x3F) << 56)
}

/// Encodes `TRXPOS` (`0x51`): `SSAX[0..10] | SSAY[16..26] | DSAX[32..42] | DSAY[48..58] | DIR[59..60]`.
#[inline]
pub const fn encode_trxpos(ssax: u16, ssay: u16, dsax: u16, dsay: u16, dir: u8) -> u64 {
    ((ssax as u64) & 0x7FF)
        | (((ssay as u64) & 0x7FF) << 16)
        | (((dsax as u64) & 0x7FF) << 32)
        | (((dsay as u64) & 0x7FF) << 48)
        | (((dir as u64) & 0x3) << 59)
}

/// Encodes `TRXREG` (`0x52`): `RRW[0..11] | RRH[32..43]`.
#[inline]
pub const fn encode_trxreg(width: u16, height: u16) -> u64 {
    ((width as u64) & 0xFFF) | (((height as u64) & 0xFFF) << 32)
}

/// Encodes `TRXDIR` (`0x53`): `0 = Host->Local`, `1 = Local->Host`, `2 = Local->Local`.
#[inline]
pub const fn encode_trxdir(xdir: u8) -> u64 {
    (xdir as u64) & 0x3
}

/// Configuration for `TEX0_1` / `TEX0_2` (`0x06` / `0x07`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tex0Config {
    pub tbp0: u16,
    pub tbw: u8,
    pub psm: PixelStorageMode,
    pub tw: u8,
    pub th: u8,
    pub use_alpha: bool,
    pub tfx: TexFunction,
    pub cbp: u16,
    pub cpsm: PixelStorageMode,
    pub csm2: bool,
    pub csa: u8,
    pub cld: u8,
}

impl Tex0Config {
    /// Encodes `TEX0`:
    /// `TBP0[0..13] | TBW[14..19] | PSM[20..25] | TW[26..29] | TH[30..33] | TCC[34] | TFX[35..36] | CBP[37..50] | CPSM[51..54] | CSM[55] | CSA[56..60] | CLD[61..63]`.
    #[inline]
    pub const fn encode(self) -> u64 {
        ((self.tbp0 as u64) & 0x3FFF)
            | (((self.tbw as u64) & 0x3F) << 14)
            | ((self.psm.as_u64() & 0x3F) << 20)
            | (((self.tw as u64) & 0xF) << 26)
            | (((self.th as u64) & 0xF) << 30)
            | ((self.use_alpha as u64) << 34)
            | (((self.tfx as u64) & 0x3) << 35)
            | (((self.cbp as u64) & 0x3FFF) << 37)
            | ((self.cpsm.as_u64() & 0xF) << 51)
            | ((self.csm2 as u64) << 55)
            | (((self.csa as u64) & 0x1F) << 56)
            | (((self.cld as u64) & 0x7) << 61)
    }
}

/// Encodes `CLAMP_1` (`0x08`): `WMS[0..1] | WMT[2..3]`.
#[inline]
pub const fn encode_clamp(wms: ClampMode, wmt: ClampMode) -> u64 {
    ((wms as u64) & 0x3) | (((wmt as u64) & 0x3) << 2)
}

/// Encodes `ST` (`0x02`): floating-point `S` in bits `[0..31]`, `T` in bits `[32..63]`.
#[inline]
pub fn encode_st(s: f32, t: f32) -> u64 {
    (s.to_bits() as u64) | ((t.to_bits() as u64) << 32)
}

/// Texture sampling filter mode encoded into GS `TEX1.MMAG` & `TEX1.MMIN`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TexFilter {
    Nearest = 0,
    Linear = 1,
}

/// Encodes `TEX1_1` (`0x14`) with fixed LOD (`LCM = 1`, `MXL = 0`) and nearest/bilinear sampling.
#[inline]
pub const fn encode_tex1(filter: TexFilter) -> u64 {
    let f = filter as u64;
    // Bit 0: LCM=1 (LOD calculation uses K), Bit 5: MMAG, Bit 6: MMIN
    1 | (f << 5) | (f << 6)
}

/// High-level GS alpha blending presets for 2D/3D rendering (`ALPHA_1`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendMode {
    Opaque = 0,
    Alpha = 1,
    Additive = 2,
    Subtractive = 3,
}

impl BlendMode {
    #[inline]
    pub const fn alpha_config(self) -> AlphaConfig {
        match self {
            Self::Opaque => AlphaConfig::OPAQUE,
            Self::Alpha => AlphaConfig::STANDARD_BLEND,
            Self::Additive => AlphaConfig::ADDITIVE,
            Self::Subtractive => AlphaConfig::SUBTRACTIVE,
        }
    }

    #[inline]
    pub const fn uses_alpha_blend(self) -> bool {
        !matches!(self, Self::Opaque)
    }
}

/// Configuration for `ALPHA_1` / `ALPHA_2` (`0x42` / `0x43`): `(A - B) * C + D`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlphaConfig {
    pub a: u8,
    pub b: u8,
    pub c: u8,
    pub d: u8,
    pub fix: u8,
}

impl AlphaConfig {
    /// Opaque replacement (`Cs`).
    pub const OPAQUE: Self = Self {
        a: 0,
        b: 2,
        c: 2,
        d: 2,
        fix: 0x80,
    };

    /// Standard Porter-Duff alpha blending: `(Cs - Cd) * As + Cd`.
    pub const STANDARD_BLEND: Self = Self {
        a: 0,
        b: 1,
        c: 0,
        d: 1,
        fix: 0x80,
    };

    /// Additive blending (particles / bloom): `(Cs - 0) * As + Cd`.
    pub const ADDITIVE: Self = Self {
        a: 0,
        b: 2,
        c: 0,
        d: 1,
        fix: 0x80,
    };

    /// Subtractive blending: `(0 - Cs) * As + Cd` (`Cd - Cs * As`, clamped to 0 via `COLCLAMP`).
    pub const SUBTRACTIVE: Self = Self {
        a: 2,
        b: 0,
        c: 0,
        d: 1,
        fix: 0x80,
    };
}

/// Encodes `ALPHA_1`: `A[0..1] | B[2..3] | C[4..5] | D[6..7] | FIX[32..39]`.
#[inline]
pub const fn encode_alpha(cfg: AlphaConfig) -> u64 {
    ((cfg.a as u64) & 0x3)
        | (((cfg.b as u64) & 0x3) << 2)
        | (((cfg.c as u64) & 0x3) << 4)
        | (((cfg.d as u64) & 0x3) << 6)
        | ((cfg.fix as u64) << 32)
}

/// Descriptor for a zero-copy DMA Path 3 (`D2` -> `GIF`) Host-to-Local VRAM image/CLUT transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VramUploadDesc {
    pub dst_tbp: u16,
    pub dst_tbw: u8,
    pub dst_psm: PixelStorageMode,
    pub width: u16,
    pub height: u16,
    pub src_phys_addr: u32,
    pub src_qwc: u32,
}

/// Maximum quadwords per `GIFtag` `IMAGE` packet (`NLOOP` is 15 bits -> max 32767; 32752 is 16-QW aligned).
pub const MAX_GIF_IMAGE_QWC: u32 = 0x7FF0;

/// Appends a zero-copy DMA Path 3 (`D2` -> `GIF`) Host-to-Local VRAM upload sequence:
/// `BITBLTBUF` + `TRXPOS(0,0)` + `TRXREG(w,h)` + `TRXDIR(0)` + chunked `[GIF IMAGE + DMA REF]` + `TEXFLUSH`.
pub fn append_vram_upload_chain(
    chain: &mut DmaChainBuilder<'_>,
    desc: VramUploadDesc,
) -> Result<(), DmaError> {
    let saved = chain.checkpoint();
    let res = (|| -> Result<(), DmaError> {
        chain.begin_cnt()?;
        chain.push_qword(GifTag::packed_ad(4, false).as_qword())?;
        chain.push_qword(Qword::from_u64_pair(
            encode_bitbltbuf(
                0,
                0,
                PixelStorageMode::Psmct32,
                desc.dst_tbp,
                desc.dst_tbw,
                desc.dst_psm,
            ),
            GsReg::Bitbltbuf as u64,
        ))?;
        chain.push_qword(Qword::from_u64_pair(encode_trxpos(0, 0, 0, 0, 0), GsReg::Trxpos as u64))?;
        chain.push_qword(Qword::from_u64_pair(
            encode_trxreg(desc.width, desc.height),
            GsReg::Trxreg as u64,
        ))?;
        chain.push_qword(Qword::from_u64_pair(encode_trxdir(0), GsReg::Trxdir as u64))?;
        chain.end_cnt()?;

        // Chunk GIF IMAGE packets at <= 32752 QWs so 15-bit NLOOP never truncates large textures (>= 512 KB).
        let is_spr = (desc.src_phys_addr & 0x8000_0000) != 0;
        let mut remaining = desc.src_qwc;
        let mut addr = desc.src_phys_addr & 0x7FFF_FFFF;
        while remaining > 0 {
            let chunk = remaining.min(MAX_GIF_IMAGE_QWC);
            chain.begin_cnt()?;
            chain.push_qword(
                GifTag::new(chunk as u16, false, false, 0, GifMode::Image, 0, 0).as_qword(),
            )?;
            chain.end_cnt()?;
            chain.push_ref(addr, chunk as u16, is_spr)?;
            addr = addr.wrapping_add(chunk * 16);
            remaining -= chunk;
        }

        // Flush GS texture cache so subsequent primitives observe the uploaded texels
        chain.begin_cnt()?;
        chain.push_qword(GifTag::packed_ad(1, true).as_qword())?;
        chain.push_qword(Qword::from_u64_pair(0, GsReg::Texflush as u64))?;
        chain.end_cnt()
    })();
    if res.is_err() {
        chain.restore(saved);
    }
    res
}
