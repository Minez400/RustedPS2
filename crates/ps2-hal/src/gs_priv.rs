//! Graphics Synthesizer Privileged Registers (EE memory-mapped at `0x1200_0000`).
//! Bit layouts verified against `ps2tek` and `ps2sdk`.

use ps2_formats::PixelStorageMode;

pub use crate::video_mode::{FramebufferDepth, GsCrtcTiming, Resolution};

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

/// Flicker-filtered dual-circuit `PMODE` matching `ps2sdk/ee/graph/src/graph_mode.c`
/// (`graph_set_output(1, 1, 1, 1, 0, 0x40)`): blends Read Circuit 1 (`y`) and Read Circuit 2 (`y+1`) 50/50.
pub const PMODE_RC1_RC2_FILTERED: u64 = encode_pmode(true, true, 1, true, false, false, 0x40);

/// NTSC 640x448 interlaced `FIELD` mode (`INT=1, FFMD=0, DPMS=0`):
/// reads alternating even/odd lines from the full 448-line framebuffer at 1:1 vertical scale.
pub const SMODE2_NTSC_448I_FIELD: u64 = encode_smode2(true, false, 0);

/// DTV 480p progressive mode (`INT=0, FFMD=1, DPMS=0`): non-interlaced 60 Hz scanout.
pub const SMODE2_PROGRESSIVE_480P: u64 = encode_smode2(false, true, 0);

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

    #[inline]
    fn write_crtc_registers(
        t: GsCrtcTiming,
        show_fbp: u16,
        fbw: u8,
        fb_psm: PixelStorageMode,
    ) {
        unsafe {
            mmio::write_u64(GS_PMODE, t.pmode);
            mmio::write_u64(GS_SMODE2, t.smode2);
            if t.flicker_filter {
                mmio::write_u64(GS_DISPFB1, encode_dispfb(show_fbp, fbw, fb_psm, 0, 0));
                mmio::write_u64(GS_DISPFB2, encode_dispfb(show_fbp, fbw, fb_psm, 0, 1));
                mmio::write_u64(
                    GS_DISPLAY1,
                    encode_display(t.dx, t.dy, t.magh, t.magv, t.dw, t.dh1),
                );
                mmio::write_u64(
                    GS_DISPLAY2,
                    encode_display(t.dx, t.dy, t.magh, t.magv, t.dw, t.dh2),
                );
            } else {
                // Clear RC1 scanout registers when switching from interlaced flicker-filter back to progressive.
                mmio::write_u64(GS_DISPFB1, 0);
                mmio::write_u64(GS_DISPLAY1, 0);
                mmio::write_u64(GS_DISPFB2, encode_dispfb(show_fbp, fbw, fb_psm, 0, 0));
                mmio::write_u64(
                    GS_DISPLAY2,
                    encode_display(t.dx, t.dy, t.magh, t.magv, t.dw, t.dh2),
                );
            }
        }
    }

    /// Resets GS hardware pipelines cleanly (`CSR_RESET + SYNC.P + GsPutIMR(0xFF00)`).
    pub fn reset_gs_hardware() {
        unsafe {
            mmio::write_u64(GS_CSR, CSR_RESET);
        }
        crate::syscall::sync_p();
        let _ = crate::syscall::gs_put_imr(0xFF00);
    }

    /// Resets the Graphics Synthesizer and initializes standard NTSC 640x448 32-bit video output
    /// with hardware RC1+RC2 flicker filter (`graph_initialize` behavior in `ps2sdk`).
    pub fn init_ntsc_640x448() {
        reset_gs_hardware();
        // INT=1 (interlaced), NTSC, FFMD=0 (FIELD mode: full 448 lines at 1:1 vertical scale)
        set_gs_crt(true, VideoMode::Ntsc, false);
        unsafe {
            mmio::write_u64(GS_PMODE, PMODE_RC1_RC2_FILTERED);
            mmio::write_u64(GS_SMODE2, SMODE2_NTSC_448I_FIELD);
            mmio::write_u64(
                GS_DISPFB1,
                encode_dispfb(0, 10, PixelStorageMode::Psmct32, 0, 0),
            );
            mmio::write_u64(
                GS_DISPFB2,
                encode_dispfb(0, 10, PixelStorageMode::Psmct32, 0, 1),
            );
            mmio::write_u64(GS_DISPLAY1, encode_display(652, 50, 3, 0, 2559, 447));
            mmio::write_u64(GS_DISPLAY2, encode_display(652, 50, 3, 0, 2559, 446));
            mmio::write_u64(GS_BGCOLOR, Rgba32::BLACK.to_gs_bgcolor());
        }
    }

    /// Initializes progressive 640x448 60Hz video output (`DTV 480p`: zero interlacing / zero scanline flicker).
    /// Mode timings match `ps2sdk/ee/graph/src/graph_mode.c` (`{ 232, 35, 1440, 480, 0x50 }`).
    pub fn init_progressive_640x448() {
        reset_gs_hardware();
        set_gs_crt(false, VideoMode::Dtv480p, true);
        unsafe {
            mmio::write_u64(GS_PMODE, PMODE_RC2_DEFAULT);
            mmio::write_u64(GS_SMODE2, SMODE2_PROGRESSIVE_480P);
            mmio::write_u64(
                GS_DISPFB2,
                encode_dispfb(0, 10, PixelStorageMode::Psmct32, 0, 0),
            );
            mmio::write_u64(GS_DISPLAY2, encode_display(312, 51, 1, 0, 1279, 447));
            mmio::write_u64(GS_BGCOLOR, Rgba32::BLACK.to_gs_bgcolor());
        }
    }

    #[inline]
    pub fn set_bgcolor(color: Rgba32) {
        unsafe {
            mmio::write_u64(GS_BGCOLOR, color.to_gs_bgcolor());
        }
    }

    /// First-time CRTC video mode setup right after `reset_gs_hardware()`.
    /// Calls `SetGsCrt` *before* any VSync wait and initializes `GS_BGCOLOR`.
    pub fn apply_video_mode_initial(
        res: Resolution,
        flicker_filter: bool,
        show_fbp: u16,
        fbw: u8,
        fb_psm: PixelStorageMode,
        bgcolor: Rgba32,
    ) {
        let t = res.crtc_timing(flicker_filter);
        set_gs_crt(t.interlaced, t.video_mode, t.frame_mode);
        write_crtc_registers(t, show_fbp, fbw, fb_psm);
        set_bgcolor(bgcolor);
    }

    /// Switches GS CRTC video mode at runtime without wiping existing eDRAM textures.
    /// Synchronizes on VSync before calling `SetGsCrt` and reprogramming display scanout registers.
    pub fn apply_video_mode(
        res: Resolution,
        flicker_filter: bool,
        show_fbp: u16,
        fbw: u8,
        fb_psm: PixelStorageMode,
    ) {
        let t = res.crtc_timing(flicker_filter);
        wait_vsync();
        set_gs_crt(t.interlaced, t.video_mode, t.frame_mode);
        write_crtc_registers(t, show_fbp, fbw, fb_psm);
    }

    /// Updates GS `DISPFB2` (and `DISPFB1` when flicker-filtered) to scan out `show_fbp`.
    #[inline]
    pub fn set_dispfb(show_fbp: u16, fbw: u8, psm: PixelStorageMode, flicker_filter: bool) {
        unsafe {
            if flicker_filter {
                mmio::write_u64(GS_DISPFB1, encode_dispfb(show_fbp, fbw, psm, 0, 0));
                mmio::write_u64(GS_DISPFB2, encode_dispfb(show_fbp, fbw, psm, 0, 1));
            } else {
                mmio::write_u64(GS_DISPFB2, encode_dispfb(show_fbp, fbw, psm, 0, 0));
            }
        }
    }

    /// Waits for the next GS vertical blank (`CSR.VSINT`).
    /// Includes explicit `nop` padding so the polling loop never triggers the R5900 short-loop erratum.
    pub fn wait_vsync() {
        unsafe {
            mmio::write_u64(GS_CSR, CSR_VSINT);
            while (mmio::read_u64(GS_CSR) & CSR_VSINT) == 0 {
                crate::syscall::spin_nops();
            }
        }
    }
}