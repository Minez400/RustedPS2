//! 3D surface materials, hardware fog config, shadow plane config, and GS `TEX0.TFX` helpers.

use ps2_formats::Rgba32;
use ps2_gs::tex_regs::TexFunction;

use crate::texture::TextureHandle;

/// Surface shading & texturing mode assigned to a 3D entity in [`crate::ecs::World`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Material {
    /// Clean Gouraud-shaded untextured geometry (no prototype checkerboard).
    #[default]
    Solid,
    /// Gouraud-shaded geometry textured with a VRAM [`TextureHandle`].
    Textured(TextureHandle),
    /// Self-lit flat color bypassing directional/point lighting.
    Emissive,
    /// Untextured wireframe outline rendered with GS `Line` primitives.
    Wireframe,
    /// Legacy built-in 64x64 prototype grid texture.
    DefaultTile,
}

/// Blending mode used by [`ShadowPlaneConfig`] when projecting grounded 3D shadows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShadowMode {
    /// Standard translucent dark shadow (`AlphaConfig::STANDARD_BLEND`).
    #[default]
    Alpha,
    /// Subtractive/darkening shadow blend.
    Darken,
}

/// Hardware GS fog settings (`FOGCOL` + per-vertex `XYZF2.F` linear attenuation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogConfig {
    pub enabled: bool,
    pub color: Rgba32,
    pub start: f32,
    pub end: f32,
}

impl FogConfig {
    pub const DISABLED: Self = Self {
        enabled: false,
        color: Rgba32::new(12, 18, 32, 0x80),
        start: 10.0,
        end: 40.0,
    };

    #[inline]
    pub const fn new(color: Rgba32, start: f32, end: f32) -> Self {
        Self {
            enabled: true,
            color,
            start,
            end,
        }
    }

    #[inline]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Computes GS `XYZF2` fog byte (`255` = near/no fog, `0` = far/full `FOGCOL`).
    #[inline]
    pub fn factor_u8(&self, view_dist: f32) -> u8 {
        if !self.enabled || !view_dist.is_finite() {
            return 255;
        }
        let span = self.end - self.start;
        if span <= 1e-4 {
            return if view_dist <= self.start { 255 } else { 0 };
        }
        let t = ((self.end - view_dist) / span).clamp(0.0, 1.0);
        (t * 255.0 + 0.5) as u8
    }
}

impl Default for FogConfig {
    fn default() -> Self {
        Self::DISABLED
    }
}

/// Grounded planar shadow projection configuration rendered inside `draw_scene()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowPlaneConfig {
    pub enabled: bool,
    pub ground_y: f32,
    pub opacity: f32,
    pub mode: ShadowMode,
    pub light_dir: [f32; 3],
}

impl ShadowPlaneConfig {
    pub const DISABLED: Self = Self {
        enabled: false,
        ground_y: 0.0,
        opacity: 0.45,
        mode: ShadowMode::Alpha,
        light_dir: [0.35, -0.9, 0.25],
    };

    #[inline]
    pub const fn new(ground_y: f32) -> Self {
        Self {
            enabled: true,
            ground_y,
            ..Self::DISABLED
        }
    }

    #[inline]
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0.0, 1.0);
        self
    }

    #[inline]
    pub const fn mode(mut self, mode: ShadowMode) -> Self {
        self.mode = mode;
        self
    }

    #[inline]
    pub const fn light_dir(mut self, dir: [f32; 3]) -> Self {
        self.light_dir = dir;
        self
    }
}

impl Default for ShadowPlaneConfig {
    fn default() -> Self {
        Self::DISABLED
    }
}

/// Patches the 2-bit `TFX` field (`bits 35..=36`) inside a pre-encoded GS `TEX0_1` register value.
#[inline]
pub const fn patch_tex0_tfx(tex0: u64, tfx: TexFunction) -> u64 {
    (tex0 & !(0x3u64 << 35)) | (((tfx as u64) & 0x3) << 35)
}
