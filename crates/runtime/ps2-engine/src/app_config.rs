//! Configuration types, error enum, and DMA staging storage for `Ps2App`.

use ps2_formats::{Align16, Qword, Rgba32};
use ps2_gs::vram::VramError;
use ps2_hal::gs_priv::{FramebufferDepth, Resolution};

use crate::app::Ps2App;
use crate::font::{FONT_ATLAS_H, FONT_ATLAS_W};
use crate::world_renderer::DEFAULT_CUBE_TEX_SIZE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineError {
    Vram(VramError),
    WorldFull,
}

impl From<VramError> for EngineError {
    fn from(value: VramError) -> Self {
        Self::Vram(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolutionReport {
    pub resolution: Resolution,
    pub depth: FramebufferDepth,
    pub vram_free_bytes: u32,
    pub textures_reloaded: bool,
}

/// Startup configuration for [`Ps2App`].
#[derive(Clone, Copy, Debug)]
pub struct AppConfig {
    pub resolution: Resolution,
    pub depth: FramebufferDepth,
    pub flicker_filter: bool,
    pub clear_color: Rgba32,
    pub rpak_bytes: Option<&'static [u8]>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            resolution: Resolution::Ntsc640x448,
            depth: FramebufferDepth::Bit16,
            flicker_filter: true,
            clear_color: Rgba32::new(10, 16, 30, 0x80),
            rpak_bytes: None,
        }
    }
}

impl AppConfig {
    #[inline]
    pub const fn resolution(mut self, res: Resolution) -> Self {
        self.resolution = res;
        self
    }

    #[inline]
    pub const fn framebuffer_depth(mut self, depth: FramebufferDepth) -> Self {
        self.depth = depth;
        self
    }

    #[inline]
    pub const fn flicker_filter(mut self, enabled: bool) -> Self {
        self.flicker_filter = enabled;
        self
    }

    #[inline]
    pub const fn clear_color(mut self, color: Rgba32) -> Self {
        self.clear_color = color;
        self
    }

    #[inline]
    pub const fn mount_embedded_rpak(mut self, bytes: &'static [u8]) -> Self {
        self.rpak_bytes = Some(bytes);
        self
    }
}

/// Optional structured callback trait for Pyrite64-style multi-method apps.
pub trait GameApp: Sized {
    fn config() -> AppConfig {
        AppConfig::default()
    }
    fn init(ps2: &mut Ps2App) -> Self;
    fn update(&mut self, ps2: &mut Ps2App, dt: f32);
    fn draw(&mut self, ps2: &mut Ps2App);
}

#[repr(C, align(16))]
pub struct BuiltinStaging {
    pub font_swizzled: Align16<[u8; FONT_ATLAS_W * FONT_ATLAS_H]>,
    pub font_clut: Align16<[u32; 256]>,
    pub cube_swizzled: Align16<[u8; DEFAULT_CUBE_TEX_SIZE * DEFAULT_CUBE_TEX_SIZE]>,
    pub cube_clut: Align16<[u32; 256]>,
    pub dma_upload: Align16<[Qword; 64]>,
}

impl BuiltinStaging {
    pub const fn new() -> Self {
        Self {
            font_swizzled: Align16::new([0u8; FONT_ATLAS_W * FONT_ATLAS_H]),
            font_clut: Align16::new([0u32; 256]),
            cube_swizzled: Align16::new([0u8; DEFAULT_CUBE_TEX_SIZE * DEFAULT_CUBE_TEX_SIZE]),
            cube_clut: Align16::new([0u32; 256]),
            dma_upload: Align16::new([Qword::ZERO; 64]),
        }
    }
}

impl Default for BuiltinStaging {
    fn default() -> Self {
        Self::new()
    }
}
