//! Graphics Synthesizer Privileged Registers (EE memory-mapped at `0x1200_0000`).
//! Bit layouts verified against `ps2tek` and `ps2sdk`.

use ps2_formats::PixelStorageMode;

pub const GS_PMODE: usize = 0x1200_0000;
pub const GS_SMODE2: usize = 0x1200_0020;
pub const GS_DISPFB1: usize = 0x1200_0070;
pub const GS_DISPLAY1: usize = 0x1200_0080;
pub const GS_DISPFB2: usize = 0x1200_0090;
pub const GS_DISPLAY2: usize = 0x1200_00A0;
pub const GS_BGCOLOR: usize = 0x1200_00E0;
pub const GS_CSR: usize = 0x1200_1000;
pub const GS_IMR: usize = 0x1200_1010;

/// `CSR` bit 3: VSync interrupt status flag (write 1 to clear before waiting).
pub const CSR_VSINT: u64 = 1 << 3;
/// `CSR` bit 9: GS hardware reset trigger.
pub const CSR_RESET: u64 = 1 << 9;

/// Standard Read Circuit 2 output `PMODE` matching `ps2sdk/ee/graph/src/graph_mode.c`
/// (`graph_set_output(0, 1, 0, 1, 0, 0x80)`):
/// `EN1=0, EN2=1, CRTMD=1, MMOD=0, AMOD=1, SLBG=0, ALP=0x80` (`0x8046`).
pub const PMODE_RC2_DEFAULT: u64 = encode_pmode(false, true, 1, false, true, false, 0x80);

/// NTSC 640x448 interlaced `FIELD` mode (`INT=1, FFMD=0, DPMS=0`):
/// reads alternating even/odd lines from the full 448-line framebuffer at 1:1 vertical scale.
/// (Setting `FFMD=1` reads consecutive lines 0..223 and stretches them 2x vertically.)
pub const SMODE2_NTSC_448I_FIELD: u64 = encode_smode2(true, false, 0);

#[inline]
pub const fn encode_pmode(
    en1: bool,
    en2: bool,
    crtmd: u8,
    mmod: bool,
    amod: bool,
    slbg: bool,
    alp: u8,
) -> u64 {
    (en1 as u64)
        | ((en2 as u64) << 1)
        | (((crtmd as u64) & 0x7) << 2)
        | ((mmod as u64) << 5)
        | ((amod as u64) << 6)
        | ((slbg as u64) << 7)
        | ((alp as u64) << 8)
}

#[inline]
pub const fn encode_smode2(interlaced: bool, ffmd: bool, dpms: u8) -> u64 {
    (interlaced as u64) | ((ffmd as u64) << 1) | (((dpms as u64) & 0x3) << 2)
}

#[inline]
pub const fn encode_dispfb(
    fbp: u16,
    fbw_in_64px: u8,
    psm: PixelStorageMode,
    dbx: u16,
    dby: u16,
) -> u64 {
    ((fbp as u64) & 0x1FF)
        | (((fbw_in_64px as u64) & 0x3F) << 9)
        | ((psm.as_u64() & 0x1F) << 15)
        | (((dbx as u64) & 0x7FF) << 32)
        | (((dby as u64) & 0x7FF) << 43)
}

#[inline]
pub const fn encode_display(dx: u16, dy: u16, magh: u8, magv: u8, dw: u16, dh: u16) -> u64 {
    ((dx as u64) & 0xFFF)
        | (((dy as u64) & 0x7FF) << 12)
        | (((magh as u64) & 0xF) << 23)
        | (((magv as u64) & 0x3) << 27)
        | (((dw as u64) & 0xFFF) << 32)
        | (((dh as u64) & 0x7FF) << 44)
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use ps2_formats::{PixelStorageMode, Rgba32};

    use super::*;
    use crate::mmio;
    use crate::syscall::{set_gs_crt, VideoMode};

    /// Resets the Graphics Synthesizer and initializes standard NTSC 640x448 32-bit video output
    /// on Read Circuit 2 (`FBP = 0`, `FBW = 10` = 640px).
    pub fn init_ntsc_640x448() {
        unsafe {
            mmio::write_u64(GS_CSR, CSR_RESET);
            // R5900 SYNC.P (`0x0000_040F`) pipeline barrier after GS reset
            core::arch::asm!(".word 0x0000040F", "nop", options(nostack));
            // Mask GS interrupt sources cleanly (same as ps2sdk `PutIMR(0xFF00)`)
            mmio::write_u64(GS_IMR, 0xFF00);
        }
        // INT=1 (interlaced), NTSC, FFMD=0 (FIELD mode: full 448 lines at 1:1 vertical scale)
        set_gs_crt(true, VideoMode::Ntsc, false);
        unsafe {
            mmio::write_u64(GS_PMODE, PMODE_RC2_DEFAULT);
            mmio::write_u64(GS_SMODE2, SMODE2_NTSC_448I_FIELD);
            mmio::write_u64(
                GS_DISPFB2,
                encode_dispfb(0, 10, PixelStorageMode::Psmct32, 0, 0),
            );
            mmio::write_u64(GS_DISPLAY2, encode_display(636, 50, 3, 0, 2559, 447));
            mmio::write_u64(GS_BGCOLOR, Rgba32::BLACK.to_gs_bgcolor());
        }
    }

    #[inline]
    pub fn set_bgcolor(color: Rgba32) {
        unsafe {
            mmio::write_u64(GS_BGCOLOR, color.to_gs_bgcolor());
        }
    }

    /// Waits for the next GS vertical blank (`CSR.VSINT`).
    /// Includes explicit `nop` padding so the polling loop never triggers the R5900 short-loop erratum.
    pub fn wait_vsync() {
        unsafe {
            mmio::write_u64(GS_CSR, CSR_VSINT);
            while (mmio::read_u64(GS_CSR) & CSR_VSINT) == 0 {
                core::arch::asm!(
                    "nop", "nop", "nop", "nop", "nop", "nop",
                    options(nomem, nostack)
                );
            }
        }
    }
}
