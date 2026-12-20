//! High-level `Screen` & Graphics Synthesizer display control namespace (`ps2::screen`).

use crate::api;
use crate::rt;

pub use ps2_engine::draw2d::Color;
pub use ps2_gs::tex_regs::{BlendMode, TexFilter, TexFunction};
pub use ps2_gs::vram::VramError;
pub use ps2_gs::vram_lru::{VramAllocation, VramBlockPool, VramPoolError, VramPoolHandle};
pub use ps2_hal::gs_priv::{FramebufferDepth, Resolution};

/// Offscreen GS eDRAM render-to-texture surface (minimaps, reflections, post-processing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderTarget {
    inner: ps2_engine::render_target::RenderTarget,
}

impl RenderTarget {
    #[inline]
    pub fn alloc(width: u16, height: u16) -> Result<Self, VramError> {
        rt::with_app(|app| app.alloc_render_target(width, height)).map(|inner| Self { inner })
    }

    #[inline]
    pub fn alloc_psm(
        width: u16,
        height: u16,
        psm: ps2_formats::PixelStorageMode,
    ) -> Result<Self, VramError> {
        rt::with_app(|app| app.alloc_render_target_psm(width, height, psm))
            .map(|inner| Self { inner })
    }

    #[inline]
    pub const fn width(&self) -> u16 {
        self.inner.width()
    }

    #[inline]
    pub const fn height(&self) -> u16 {
        self.inner.height()
    }

    #[inline]
    pub const fn raw(&self) -> ps2_engine::render_target::RenderTarget {
        self.inner
    }

    /// Binds this render target, runs `draw_pass`, and restores the previous framebuffer + `TEXFLUSH`.
    pub fn render(&self, draw_pass: impl FnOnce()) {
        struct UnbindGuard(ps2_engine::render_target::RenderTarget);
        impl Drop for UnbindGuard {
            fn drop(&mut self) {
                let _ = rt::try_with_app(|app| app.unbind_render_target(&self.0));
            }
        }
        if !rt::with_app(|app| app.bind_render_target(&self.inner)) {
            return;
        }
        let _guard = UnbindGuard(self.inner);
        draw_pass();
    }

    /// Draws the rendered surface onto the active framebuffer at `(x, y)` with size `(w, h)`.
    #[inline]
    pub fn draw_at(&self, x: f32, y: f32, w: f32, h: f32) {
        self.draw_tinted(x, y, w, h, ps2_formats::Rgba32::WHITE, BlendMode::Alpha);
    }

    /// Draws the rendered surface with custom GS tint and [`BlendMode`] (e.g. `Additive` bloom pass).
    #[inline]
    pub fn draw_tinted(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: ps2_formats::Rgba32,
        blend: BlendMode,
    ) {
        rt::with_app(|app| app.draw_render_target(&self.inner, x, y, w, h, tint, blend));
    }
}

/// Display, framebuffer clear, scissor, VSync, and VRAM telemetry namespace (`Screen`).
pub struct Screen;

impl Screen {
    #[inline]
    pub fn clear(color: ps2_formats::Rgba32) {
        api::set_clear_color(color);
    }

    #[inline]
    pub fn set_mode(res: Resolution) -> bool {
        api::set_resolution(res)
    }

    #[inline]
    pub fn set_depth(depth: FramebufferDepth) -> bool {
        rt::with_app(|app| app.set_16bit_color(matches!(depth, FramebufferDepth::Bit16)).is_ok())
    }

    /// Enables or disables GS 4x4 Bayer dithering (`DTHE`). Disabling eliminates grid patterns in 16-bit 2D.
    #[inline]
    pub fn set_dither(enabled: bool) {
        rt::with_app(|app| app.set_dither(enabled));
    }

    /// Switches to 640x448 progressive (`480p`, zero interlacing or scanline flicker).
    #[inline]
    pub fn set_progressive() -> bool {
        api::set_resolution(Resolution::Ntsc640x448Progressive)
    }

    /// Switches to crisp non-interlaced `320x240` (`240p`).
    #[inline]
    pub fn set_240p() -> bool {
        api::set_resolution(Resolution::Ntsc320x240)
    }

    /// Switches to PAL EDTV progressive `640x576p` (auto-enables 16-bit color if needed).
    #[inline]
    pub fn set_576p() -> bool {
        api::set_resolution(Resolution::Dtv576p)
    }

    /// Switches to HDTV `720p` (`640x360` scaled `2x2` to `1280x720`, square-pixel 16:9).
    #[inline]
    pub fn set_720p() -> bool {
        api::set_resolution(Resolution::Dtv720p)
    }

    /// Switches to HDTV `1080i` (`960x540` interlaced `1920x1080i`, auto-enables 16-bit color).
    #[inline]
    pub fn set_1080i() -> bool {
        api::set_resolution(Resolution::Dtv1080i)
    }

    /// Switches to VESA `VGA 640x480 @ 60 Hz`.
    #[inline]
    pub fn set_vga_640x480() -> bool {
        api::set_resolution(Resolution::Vga640x480)
    }

    /// Switches to VESA `SVGA 800x600 @ 60 Hz` (auto-enables 16-bit color).
    #[inline]
    pub fn set_vga_800x600() -> bool {
        api::set_resolution(Resolution::Vga800x600)
    }

    #[inline]
    pub const fn supported_resolutions() -> &'static [Resolution] {
        Resolution::all_presets()
    }

    #[inline]
    pub fn size() -> (u16, u16) {
        api::screen_size()
    }

    #[inline]
    pub fn free_vram_kb() -> usize {
        api::free_vram_kb() as usize
    }

    #[inline]
    pub fn wait_vblank() {
        #[cfg(target_arch = "mips")]
        ps2_hal::gs_priv::hw::wait_vsync();
    }

    #[inline]
    pub fn set_scissor(x0: u16, y0: u16, x1: u16, y1: u16) {
        rt::with_app(|app| app.set_scissor(x0, y0, x1, y1));
    }

    #[inline]
    pub fn reset_scissor() {
        rt::with_app(|app| app.reset_scissor());
    }
}
