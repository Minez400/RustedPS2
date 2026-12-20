//! PlayStation 2 GS video display presets & CRTC timings verified against
//! `ps2sdk/ee/graph/src/graph_mode.c` and `gsKit/ee/gs/src/gsInit.c`.

use ps2_formats::PixelStorageMode;

use crate::gs_priv::{
    PMODE_RC1_RC2_FILTERED, PMODE_RC2_DEFAULT, SMODE2_NTSC_448I_FIELD, SMODE2_PROGRESSIVE_480P,
};
use crate::syscall::VideoMode;

/// Framebuffer + Z-Buffer bit-depth preset.
///
/// Using [`FramebufferDepth::Bit16`] cuts framebuffer + Z-buffer VRAM consumption in half
/// and unlocks high-resolution EDTV/HDTV/VESA modes (`720x480p`, `576p`, `720p`, `800x600`, `1080i`)
/// inside the PS2 GS's 4 MB eDRAM.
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

/// Verified PlayStation 2 GS video display presets (SDTV NTSC/PAL, EDTV 480p/576p, HDTV 720p/1080i, VESA VGA).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// `256x224` NTSC Non-Interlaced (`240p` retro pixel-art, 59.94 Hz).
    Ntsc256x224,
    /// `320x224` NTSC Non-Interlaced (`240p`, 59.94 Hz, minimal VRAM footprint).
    Ntsc320x224,
    /// `320x240` NTSC Non-Interlaced (`240p`, 59.94 Hz, full vertical 240 lines).
    Ntsc320x240,
    /// `512x224` NTSC Non-Interlaced (`240p` zero flicker, 59.94 Hz).
    Ntsc512x224,
    /// `512x448` NTSC Interlaced Field (59.94 Hz, balanced 3D + HUD).
    Ntsc512x448,
    /// `640x224` NTSC Non-Interlaced (`240p` horizontal hi-res without interlace flicker).
    Ntsc640x224,
    /// `640x448` NTSC Interlaced Field (59.94 Hz, default PS2 standard).
    Ntsc640x448,
    /// `640x448` DTV 480p Progressive (`0x50`, 59.94 Hz, zero scanline flicker).
    Ntsc640x448Progressive,
    /// `640x480` DTV 480p Progressive (`0x50`, 59.94 Hz, full 480 lines).
    Dtv480p640x480,
    /// `720x480` DTV 480p Progressive Widescreen (`0x50`, requires `Bit16` in 4 MB VRAM).
    Dtv480p720x480,
    /// `320x256` PAL Non-Interlaced (`288p` retro, 50 Hz).
    Pal320x256,
    /// `512x512` PAL Interlaced Field (`0x03`, 50 Hz).
    Pal512x512,
    /// `640x256` PAL Non-Interlaced (`288p` hi-res progressive, 50 Hz).
    Pal640x256,
    /// `640x512` PAL Interlaced Field (`0x03`, 50 Hz European standard).
    Pal640x512,
    /// `640x576` DTV 576p PAL Progressive (`0x53`, 50 Hz, BIOS >= 2.20, requires `Bit16`).
    Dtv576p,
    /// `640x360` HDTV 720p (`0x52`, `MAGH=1, MAGV=1` -> `1280x720p` 1:1 square-pixel 16:9 scanout).
    Dtv720p,
    /// `640x540` HDTV 1080i (`0x51`, `MAGH=2, MAGV=1` -> `1920x1080i` 60 Hz scanout).
    Dtv1080i640x540,
    /// `960x540` HDTV 1080i Hi-Res (`0x51`, `MAGH=1, MAGV=1` -> `1920x1080i`, requires `Bit16`).
    Dtv1080i,
    /// `640x480` VESA VGA 60 Hz (`0x1A`).
    Vga640x480,
    /// `640x480` VESA VGA 75 Hz (`0x1C`).
    Vga640x480_75,
    /// `800x600` VESA SVGA 60 Hz (`0x2B`, requires `Bit16` in 4 MB VRAM).
    Vga800x600,
    /// `640x768` VESA XGA (`0x3B`, `MAGH=2` -> `1024x768 @ 60 Hz`, requires `Bit16`).
    Vga640x768,
}

pub const ALL_RESOLUTIONS: [Resolution; 22] = [
    Resolution::Ntsc256x224,
    Resolution::Ntsc320x224,
    Resolution::Ntsc320x240,
    Resolution::Ntsc512x224,
    Resolution::Ntsc512x448,
    Resolution::Ntsc640x224,
    Resolution::Ntsc640x448,
    Resolution::Ntsc640x448Progressive,
    Resolution::Dtv480p640x480,
    Resolution::Dtv480p720x480,
    Resolution::Pal320x256,
    Resolution::Pal512x512,
    Resolution::Pal640x256,
    Resolution::Pal640x512,
    Resolution::Dtv576p,
    Resolution::Dtv720p,
    Resolution::Dtv1080i640x540,
    Resolution::Dtv1080i,
    Resolution::Vga640x480,
    Resolution::Vga640x480_75,
    Resolution::Vga800x600,
    Resolution::Vga640x768,
];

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

#[inline]
const fn crtc_progressive(
    video_mode: VideoMode,
    dx: u16,
    dy: u16,
    magh: u8,
    dw: u16,
    height: u16,
) -> GsCrtcTiming {
    crtc_progressive_scaled(video_mode, dx, dy, (magh, 0), dw, height)
}

#[inline]
const fn crtc_progressive_scaled(
    video_mode: VideoMode,
    dx: u16,
    dy: u16,
    mag: (u8, u8),
    dw: u16,
    height: u16,
) -> GsCrtcTiming {
    let (magh, magv) = mag;
    let dh = height - 1;
    GsCrtcTiming {
        video_mode,
        interlaced: false,
        frame_mode: true,
        smode2: SMODE2_PROGRESSIVE_480P,
        pmode: PMODE_RC2_DEFAULT,
        dx,
        dy,
        magh,
        magv,
        dw,
        dh1: dh,
        dh2: dh,
        flicker_filter: false,
    }
}

#[inline]
const fn crtc_interlaced(
    video_mode: VideoMode,
    pos: (u16, u16),
    mag: (u8, u8),
    dw: u16,
    display_height: u16,
    flicker_filter: bool,
) -> GsCrtcTiming {
    let (dx, dy) = pos;
    let (magh, magv) = mag;
    let dh1 = display_height - 1;
    let dh2 = if flicker_filter {
        dh1.saturating_sub((magv as u16) + 1)
    } else {
        dh1
    };
    GsCrtcTiming {
        video_mode,
        interlaced: true,
        frame_mode: false,
        smode2: SMODE2_NTSC_448I_FIELD,
        pmode: if flicker_filter {
            PMODE_RC1_RC2_FILTERED
        } else {
            PMODE_RC2_DEFAULT
        },
        dx,
        dy,
        magh,
        magv,
        dw,
        dh1,
        dh2,
        flicker_filter,
    }
}

impl Resolution {
    #[inline]
    pub const fn all_presets() -> &'static [Resolution] {
        &ALL_RESOLUTIONS
    }

    #[inline]
    pub const fn dimensions(self) -> (u16, u16) {
        match self {
            Self::Ntsc256x224 => (256, 224),
            Self::Ntsc320x224 => (320, 224),
            Self::Ntsc320x240 => (320, 240),
            Self::Ntsc512x224 => (512, 224),
            Self::Ntsc512x448 => (512, 448),
            Self::Ntsc640x224 => (640, 224),
            Self::Ntsc640x448 | Self::Ntsc640x448Progressive => (640, 448),
            Self::Dtv480p640x480 | Self::Vga640x480 | Self::Vga640x480_75 => (640, 480),
            Self::Dtv480p720x480 => (720, 480),
            Self::Pal320x256 => (320, 256),
            Self::Pal512x512 => (512, 512),
            Self::Pal640x256 => (640, 256),
            Self::Pal640x512 => (640, 512),
            Self::Dtv576p => (640, 576),
            Self::Dtv720p => (640, 360),
            Self::Dtv1080i640x540 => (640, 540),
            Self::Dtv1080i => (960, 540),
            Self::Vga800x600 => (800, 600),
            Self::Vga640x768 => (640, 768),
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

    /// Minimum framebuffer bit-depth required to fit double-buffered FB + Z-Buffer in 4 MB GS eDRAM.
    #[inline]
    pub const fn min_depth(self) -> FramebufferDepth {
        match self {
            Self::Dtv480p720x480
            | Self::Dtv576p
            | Self::Dtv1080i
            | Self::Vga800x600
            | Self::Vga640x768 => FramebufferDepth::Bit16,
            _ => FramebufferDepth::Bit32,
        }
    }

    #[inline]
    pub const fn supports_depth(self, depth: FramebufferDepth) -> bool {
        !matches!(
            (self.min_depth(), depth),
            (FramebufferDepth::Bit16, FramebufferDepth::Bit32)
        )
    }

    #[inline]
    pub const fn recommended_depth(self, preferred: FramebufferDepth) -> FramebufferDepth {
        if self.supports_depth(preferred) {
            preferred
        } else {
            self.min_depth()
        }
    }

    #[inline]
    pub const fn is_interlaced(self) -> bool {
        matches!(
            self,
            Self::Ntsc512x448
                | Self::Ntsc640x448
                | Self::Pal512x512
                | Self::Pal640x512
                | Self::Dtv1080i640x540
                | Self::Dtv1080i
        )
    }

    #[inline]
    pub const fn is_widescreen(self) -> bool {
        matches!(
            self,
            Self::Dtv480p720x480 | Self::Dtv720p | Self::Dtv1080i640x540 | Self::Dtv1080i
        )
    }

    #[inline]
    pub const fn target_hz(self) -> f32 {
        match self {
            Self::Pal320x256
            | Self::Pal512x512
            | Self::Pal640x256
            | Self::Pal640x512
            | Self::Dtv576p => 50.0,
            Self::Vga640x480_75 => 75.0,
            Self::Vga640x480 | Self::Vga800x600 | Self::Vga640x768 => 60.0,
            _ => 59.94,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ntsc256x224 => "256x224 NI",
            Self::Ntsc320x224 => "320x224 NI",
            Self::Ntsc320x240 => "320x240 NI",
            Self::Ntsc512x224 => "512x224 NI",
            Self::Ntsc512x448 => "512x448i",
            Self::Ntsc640x224 => "640x224 NI",
            Self::Ntsc640x448 => "640x448i",
            Self::Ntsc640x448Progressive => "640x448p",
            Self::Dtv480p640x480 => "640x480p",
            Self::Dtv480p720x480 => "720x480p",
            Self::Pal320x256 => "320x256 PAL",
            Self::Pal512x512 => "512x512 PAL",
            Self::Pal640x256 => "640x256 PAL",
            Self::Pal640x512 => "640x512 PAL",
            Self::Dtv576p => "640x576p",
            Self::Dtv720p => "720p (640x360)",
            Self::Dtv1080i640x540 => "1080i (640x540)",
            Self::Dtv1080i => "1080i (960x540)",
            Self::Vga640x480 => "VGA 640x480@60",
            Self::Vga640x480_75 => "VGA 640x480@75",
            Self::Vga800x600 => "SVGA 800x600@60",
            Self::Vga640x768 => "XGA 640x768@60",
        }
    }

    /// Computes exact GS `SMODE2`/`PMODE`/`DISPLAY1`/`DISPLAY2` fields from `ps2sdk/graph_mode.c`.
    pub const fn crtc_timing(self, flicker_filter: bool) -> GsCrtcTiming {
        match self {
            Self::Ntsc256x224 => crtc_progressive(VideoMode::Ntsc, 652, 26, 9, 2559, 224),
            Self::Ntsc320x224 => crtc_progressive(VideoMode::Ntsc, 652, 26, 7, 2559, 224),
            Self::Ntsc320x240 => crtc_progressive(VideoMode::Ntsc, 652, 18, 7, 2559, 240),
            Self::Ntsc512x224 => crtc_progressive(VideoMode::Ntsc, 652, 26, 4, 2559, 224),
            Self::Ntsc512x448 => {
                crtc_interlaced(VideoMode::Ntsc, (652, 50), (4, 0), 2559, 448, flicker_filter)
            }
            Self::Ntsc640x224 => crtc_progressive(VideoMode::Ntsc, 652, 26, 3, 2559, 224),
            Self::Ntsc640x448 => {
                crtc_interlaced(VideoMode::Ntsc, (652, 50), (3, 0), 2559, 448, flicker_filter)
            }
            Self::Ntsc640x448Progressive => {
                crtc_progressive(VideoMode::Dtv480p, 312, 51, 1, 1279, 448)
            }
            Self::Dtv480p640x480 => crtc_progressive(VideoMode::Dtv480p, 312, 35, 1, 1279, 480),
            Self::Dtv480p720x480 => crtc_progressive(VideoMode::Dtv480p, 232, 35, 1, 1439, 480),
            Self::Pal320x256 => crtc_progressive(VideoMode::Pal, 680, 37, 7, 2559, 256),
            Self::Pal512x512 => {
                crtc_interlaced(VideoMode::Pal, (680, 72), (4, 0), 2559, 512, flicker_filter)
            }
            Self::Pal640x256 => crtc_progressive(VideoMode::Pal, 680, 37, 3, 2559, 256),
            Self::Pal640x512 => {
                crtc_interlaced(VideoMode::Pal, (680, 72), (3, 0), 2559, 512, flicker_filter)
            }
            Self::Dtv576p => crtc_progressive(VideoMode::Dtv576p, 335, 44, 1, 1279, 576),
            Self::Dtv720p => crtc_progressive_scaled(VideoMode::Dtv720p, 302, 24, (1, 1), 1279, 720),
            Self::Dtv1080i640x540 => crtc_interlaced(
                VideoMode::Dtv1080i,
                (238, 80),
                (2, 1),
                1919,
                1080,
                flicker_filter,
            ),
            Self::Dtv1080i => crtc_interlaced(
                VideoMode::Dtv1080i,
                (238, 80),
                (1, 1),
                1919,
                1080,
                flicker_filter,
            ),
            Self::Vga640x480 => crtc_progressive(VideoMode::Vga640_60, 280, 18, 1, 1279, 480),
            Self::Vga640x480_75 => crtc_progressive(VideoMode::Vga640_75, 360, 18, 1, 1279, 480),
            Self::Vga800x600 => crtc_progressive(VideoMode::Vga800_60, 465, 25, 1, 1599, 600),
            Self::Vga640x768 => crtc_progressive(VideoMode::Vga1024_60, 644, 30, 2, 1919, 768),
        }
    }
}
