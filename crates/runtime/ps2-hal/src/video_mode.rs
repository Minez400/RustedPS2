//! PlayStation 2 GS video display presets & CRTC timings verified against `ps2sdk/ee/graph/src/graph_mode.c`.

use ps2_formats::PixelStorageMode;

use crate::gs_priv::{
    encode_smode2, PMODE_RC1_RC2_FILTERED, PMODE_RC2_DEFAULT, SMODE2_NTSC_448I_FIELD,
    SMODE2_PROGRESSIVE_480P,
};
use crate::syscall::VideoMode;

/// Framebuffer + Z-Buffer bit-depth preset.
///
/// Using [`FramebufferDepth::Bit16`] cuts framebuffer + Z-buffer VRAM consumption in half
/// (freeing ~1.68 MB extra eDRAM at `640x448` for textures and custom fonts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FramebufferDepth {
    Bit32,
    Bit16,
}

impl FramebufferDepth {
    #[inline]
    pub const fn fb_psm(self) -> PixelStorageMode {
        match self {
            Self::Bit32 => PixelStorageMode::Psmct32,
            Self::Bit16 => PixelStorageMode::Psmct16s,
        }
    }

    #[inline]
    pub const fn zb_psm(self) -> PixelStorageMode {
        match self {
            Self::Bit32 => PixelStorageMode::Psmz24,
            Self::Bit16 => PixelStorageMode::Psmz16s,
        }
    }

    #[inline]
    pub const fn bit_depth(self) -> u8 {
        match self {
            Self::Bit32 => 32,
            Self::Bit16 => 16,
        }
    }
}

/// Verified PlayStation 2 GS video display presets matching `ps2sdk/ee/graph/src/graph_mode.c`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// `320x224` NTSC Non-Interlaced (60 Hz, crisp scanlines, minimal VRAM footprint).
    Ntsc320x224,
    /// `512x448` NTSC Interlaced Field (60 Hz, good balance for textured 3D + HUD).
    Ntsc512x448,
    /// `640x448` NTSC Interlaced Field (60 Hz, default full resolution).
    Ntsc640x448,
    /// `640x448` DTV 480p Progressive (`0x50`, 60 Hz scanout without interlace flicker).
    Ntsc640x448Progressive,
    /// `640x512` PAL Interlaced Field (`0x03`, 50 Hz European standard).
    Pal640x512,
}

/// Exact CRTC register configuration computed for a [`Resolution`] + flicker filter choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GsCrtcTiming {
    pub video_mode: VideoMode,
    pub interlaced: bool,
    pub frame_mode: bool,
    pub smode2: u64,
    pub pmode: u64,
    pub dx: u16,
    pub dy: u16,
    pub magh: u8,
    pub magv: u8,
    pub dw: u16,
    pub dh1: u16,
    pub dh2: u16,
    pub flicker_filter: bool,
}

impl Resolution {
    #[inline]
    pub const fn dimensions(self) -> (u16, u16) {
        match self {
            Self::Ntsc320x224 => (320, 224),
            Self::Ntsc512x448 => (512, 448),
            Self::Ntsc640x448 | Self::Ntsc640x448Progressive => (640, 448),
            Self::Pal640x512 => (640, 512),
        }
    }

    #[inline]
    pub const fn width(self) -> u16 {
        self.dimensions().0
    }

    #[inline]
    pub const fn height(self) -> u16 {
        self.dimensions().1
    }

    #[inline]
    pub const fn target_hz(self) -> f32 {
        match self {
            Self::Pal640x512 => 50.0,
            _ => 59.94,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ntsc320x224 => "320x224 NI",
            Self::Ntsc512x448 => "512x448i",
            Self::Ntsc640x448 => "640x448i",
            Self::Ntsc640x448Progressive => "640x448p",
            Self::Pal640x512 => "640x512 PAL",
        }
    }

    /// Computes exact GS `SMODE2`/`PMODE`/`DISPLAY1`/`DISPLAY2` fields from `ps2sdk/graph_mode.c`.
    pub const fn crtc_timing(self, flicker_filter: bool) -> GsCrtcTiming {
        match self {
            Self::Ntsc320x224 => GsCrtcTiming {
                video_mode: VideoMode::Ntsc,
                interlaced: false,
                frame_mode: true,
                smode2: encode_smode2(false, true, 0),
                pmode: PMODE_RC2_DEFAULT,
                dx: 652,
                dy: 26,
                magh: 7,
                magv: 0,
                dw: 2559,
                dh1: 223,
                dh2: 223,
                flicker_filter: false,
            },
            Self::Ntsc512x448 => {
                let ff = flicker_filter;
                GsCrtcTiming {
                    video_mode: VideoMode::Ntsc,
                    interlaced: true,
                    frame_mode: false,
                    smode2: SMODE2_NTSC_448I_FIELD,
                    pmode: if ff { PMODE_RC1_RC2_FILTERED } else { PMODE_RC2_DEFAULT },
                    dx: 652,
                    dy: 50,
                    magh: 4,
                    magv: 0,
                    dw: 2559,
                    dh1: 447,
                    dh2: if ff { 446 } else { 447 },
                    flicker_filter: ff,
                }
            }
            Self::Ntsc640x448 => {
                let ff = flicker_filter;
                GsCrtcTiming {
                    video_mode: VideoMode::Ntsc,
                    interlaced: true,
                    frame_mode: false,
                    smode2: SMODE2_NTSC_448I_FIELD,
                    pmode: if ff { PMODE_RC1_RC2_FILTERED } else { PMODE_RC2_DEFAULT },
                    dx: 652,
                    dy: 50,
                    magh: 3,
                    magv: 0,
                    dw: 2559,
                    dh1: 447,
                    dh2: if ff { 446 } else { 447 },
                    flicker_filter: ff,
                }
            }
            Self::Ntsc640x448Progressive => GsCrtcTiming {
                video_mode: VideoMode::Dtv480p,
                interlaced: false,
                frame_mode: true,
                smode2: SMODE2_PROGRESSIVE_480P,
                pmode: PMODE_RC2_DEFAULT,
                dx: 312,
                dy: 51,
                magh: 1,
                magv: 0,
                dw: 1279,
                dh1: 447,
                dh2: 447,
                flicker_filter: false,
            },
            Self::Pal640x512 => {
                let ff = flicker_filter;
                GsCrtcTiming {
                    video_mode: VideoMode::Pal,
                    interlaced: true,
                    frame_mode: false,
                    smode2: SMODE2_NTSC_448I_FIELD,
                    pmode: if ff { PMODE_RC1_RC2_FILTERED } else { PMODE_RC2_DEFAULT },
                    dx: 680,
                    dy: 72,
                    magh: 3,
                    magv: 0,
                    dw: 2559,
                    dh1: 511,
                    dh2: if ff { 510 } else { 511 },
                    flicker_filter: ff,
                }
            }
        }
    }
}
