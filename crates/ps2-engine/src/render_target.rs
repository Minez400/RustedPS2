//! Offscreen GS `RenderTarget` for render-to-texture effects, minimaps, and split-screen passes.

use ps2_formats::PixelStorageMode;
use ps2_gs::swizzle::log2_pow2;
use ps2_gs::tex_regs::{Tex0Config, TexFunction};
use ps2_gs::vram::{VramAllocator, VramBufferAlloc, VramError, GS_VRAM_BLOCKS_PER_PAGE};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{encode_frame, encode_scissor, encode_xyoffset, GsReg};

use crate::texture::TextureInfo;

/// Page-aligned offscreen GS render target inside 4 MB eDRAM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderTarget {
    width: u16,
    height: u16,
    alloc: VramBufferAlloc,
    tex0: u64,
    epoch: u32,
}

impl RenderTarget {
    /// Allocates a page-aligned offscreen framebuffer in `vram` and precomputes its `TEX0` descriptor.
    pub fn alloc(
        vram: &mut VramAllocator,
        width: u16,
        height: u16,
        psm: PixelStorageMode,
    ) -> Result<Self, VramError> {
        Self::alloc_with_epoch(vram, width, height, psm, 0)
    }

    /// Allocates a page-aligned offscreen framebuffer tagged with display/VRAM generation `epoch`.
    pub fn alloc_with_epoch(
        vram: &mut VramAllocator,
        width: u16,
        height: u16,
        psm: PixelStorageMode,
        epoch: u32,
    ) -> Result<Self, VramError> {
        if width == 0 || height == 0 || width > 1024 || height > 1024 {
            return Err(VramError::InvalidDimensions);
        }
        let pw = width.next_power_of_two();
        let ph = height.next_power_of_two();
        let tw = log2_pow2(pw).ok_or(VramError::InvalidDimensions)?;
        let th = log2_pow2(ph).ok_or(VramError::InvalidDimensions)?;
        let alloc = vram
            .alloc_framebuffer(width, height, psm)
            .ok_or(VramError::OutOfMemory)?;
        let tex0 = Tex0Config {
            tbp0: alloc.fbp * GS_VRAM_BLOCKS_PER_PAGE,
            tbw: alloc.fbw,
            psm,
            tw,
            th,
            use_alpha: true,
            tfx: TexFunction::Modulate,
            cbp: 0,
            cpsm: PixelStorageMode::Psmct32,
            csm2: false,
            csa: 0,
            cld: 0,
        }
        .encode();
        Ok(Self {
            width,
            height,
            alloc,
            tex0,
            epoch,
        })
    }

    #[inline]
    pub const fn epoch(&self) -> u32 {
        self.epoch
    }

    #[inline]
    pub const fn width(&self) -> u16 {
        self.width
    }

    #[inline]
    pub const fn height(&self) -> u16 {
        self.height
    }

    #[inline]
    pub const fn alloc_info(&self) -> VramBufferAlloc {
        self.alloc
    }

    #[inline]
    pub const fn as_tex0(&self) -> u64 {
        self.tex0
    }

    /// Exposes this render target as a [`TextureInfo`] compatible with `Draw2d` / `sprite`.
    #[inline]
    pub fn as_texture_info(&self) -> TextureInfo {
        TextureInfo {
            padded_w: self.width.next_power_of_two().min(1024),
            padded_h: self.height.next_power_of_two().min(1024),
            content_w: self.width,
            content_h: self.height,
            tex0: self.tex0,
            psm: self.alloc.psm,
            tbp: self.alloc.fbp * GS_VRAM_BLOCKS_PER_PAGE,
            cbp: 0,
            blocks: self.alloc.pages * GS_VRAM_BLOCKS_PER_PAGE,
            pinned: true,
        }
    }

    /// Emits `FRAME_1`, `SCISSOR_1`, and `XYOFFSET_1` matching `UiContext` origin to render into this target.
    pub fn emit_bind<const N: usize>(&self, pkt: &mut GifPacket<N>) {
        let _ = pkt.push_ad(
            GsReg::Frame1,
            encode_frame(self.alloc.fbp, self.alloc.fbw, self.alloc.psm, 0),
        );
        let _ = pkt.push_ad(
            GsReg::Scissor1,
            encode_scissor(0, self.width.saturating_sub(1), 0, self.height.saturating_sub(1)),
        );
        let half_w_fixed = 2048u16.saturating_sub(self.width / 2) << 4;
        let half_h_fixed = 2048u16.saturating_sub(self.height / 2) << 4;
        let _ = pkt.push_ad(GsReg::Xyoffset1, encode_xyoffset(half_w_fixed, half_h_fixed));
    }

    /// Restores the main screen draw framebuffer, scissor, GS primitive origin (`2048`), and flushes TEX cache.
    pub fn emit_unbind<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        main_fbp: u16,
        main_fbw: u8,
        main_psm: PixelStorageMode,
        screen_w: u16,
        screen_h: u16,
    ) {
        let _ = pkt.push_ad(
            GsReg::Frame1,
            encode_frame(main_fbp, main_fbw, main_psm, 0),
        );
        let _ = pkt.push_ad(
            GsReg::Scissor1,
            encode_scissor(0, screen_w.saturating_sub(1), 0, screen_h.saturating_sub(1)),
        );
        let half_w_fixed = 2048u16.saturating_sub(screen_w / 2) << 4;
        let half_h_fixed = 2048u16.saturating_sub(screen_h / 2) << 4;
        let _ = pkt.push_ad(GsReg::Xyoffset1, encode_xyoffset(half_w_fixed, half_h_fixed));
        let _ = pkt.push_ad(GsReg::Texflush, 0);
    }
}
