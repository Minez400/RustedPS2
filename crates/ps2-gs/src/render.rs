//! Double-buffered GS display swap manager and zero-allocation `MaterialKey` draw-call sorter.

use ps2_formats::PixelStorageMode;
use ps2_hal::gs_priv::{FramebufferDepth, Resolution};

use crate::vram::{DisplayVramLayout, VramAllocator, VramError};

/// Manages tear-free GS double buffering between two VRAM framebuffers (`fb0` / `fb1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GsDoubleBuffer {
    fbp: [u16; 2],
    fbw: u8,
    psm: PixelStorageMode,
    draw_index: usize,
    flicker_filter: bool,
}

impl GsDoubleBuffer {
    #[inline]
    pub const fn new(fbp0: u16, fbp1: u16, fbw: u8, psm: PixelStorageMode) -> Self {
        Self {
            fbp: [fbp0, fbp1],
            fbw,
            psm,
            draw_index: 0,
            flicker_filter: false,
        }
    }

    #[inline]
    pub const fn new_filtered(fbp0: u16, fbp1: u16, fbw: u8, psm: PixelStorageMode) -> Self {
        Self {
            flicker_filter: true,
            ..Self::new(fbp0, fbp1, fbw, psm)
        }
    }

    #[inline]
    pub const fn draw_fbp(&self) -> u16 {
        self.fbp[self.draw_index]
    }

    #[inline]
    pub const fn display_fbp(&self) -> u16 {
        self.fbp[self.draw_index ^ 1]
    }

    #[inline]
    pub const fn fbw(&self) -> u8 {
        self.fbw
    }

    #[inline]
    pub const fn psm(&self) -> PixelStorageMode {
        self.psm
    }

    #[inline]
    pub const fn flicker_filter(&self) -> bool {
        self.flicker_filter
    }

    #[inline]
    pub fn swap(&mut self) {
        self.draw_index ^= 1;
    }

    /// Reallocates display VRAM buffers and updates double-buffer state without hardware writes (host-testable).
    pub fn reconfigure_layout(
        &mut self,
        vram: &mut VramAllocator,
        res: Resolution,
        depth: FramebufferDepth,
        flicker_filter: bool,
    ) -> Result<DisplayVramLayout, VramError> {
        self.reconfigure_layout_inner(vram, res, depth, flicker_filter, false)
    }

    /// Same as [`Self::reconfigure_layout`], compacting the VRAM watermark when display buffers shrink
    /// so freed eDRAM becomes immediately available after reloading textures.
    pub fn reconfigure_layout_compacting(
        &mut self,
        vram: &mut VramAllocator,
        res: Resolution,
        depth: FramebufferDepth,
        flicker_filter: bool,
    ) -> Result<DisplayVramLayout, VramError> {
        self.reconfigure_layout_inner(vram, res, depth, flicker_filter, true)
    }

    fn reconfigure_layout_inner(
        &mut self,
        vram: &mut VramAllocator,
        res: Resolution,
        depth: FramebufferDepth,
        flicker_filter: bool,
        compact_on_shrink: bool,
    ) -> Result<DisplayVramLayout, VramError> {
        let (w, h) = res.dimensions();
        let layout = if compact_on_shrink {
            vram.reconfigure_display_compacting(w, h, depth)?
        } else {
            vram.reconfigure_display(w, h, depth)?
        };
        let timing = res.crtc_timing(flicker_filter);
        self.fbp = [layout.fb0.fbp, layout.fb1.fbp];
        self.fbw = layout.fb0.fbw;
        self.psm = layout.fb0.psm;
        self.draw_index = 0;
        self.flicker_filter = timing.flicker_filter;
        Ok(layout)
    }

    /// Reallocates VRAM framebuffers and atomically switches GS CRTC scanout on PS2 hardware.
    #[cfg(target_arch = "mips")]
    pub fn reconfigure(
        &mut self,
        vram: &mut VramAllocator,
        res: Resolution,
        depth: FramebufferDepth,
        flicker_filter: bool,
    ) -> Result<DisplayVramLayout, VramError> {
        let layout = self.reconfigure_layout(vram, res, depth, flicker_filter)?;
        ps2_hal::gs_priv::hw::apply_video_mode(
            res,
            self.flicker_filter,
            self.display_fbp(),
            self.fbw,
            self.psm,
        );
        Ok(layout)
    }

    /// Reallocates VRAM framebuffers, compacting reclaimed eDRAM when shrinking or clearing scene textures,
    /// and switches GS CRTC scanout on PS2 hardware.
    #[cfg(target_arch = "mips")]
    pub fn reconfigure_compacting(
        &mut self,
        vram: &mut VramAllocator,
        res: Resolution,
        depth: FramebufferDepth,
        flicker_filter: bool,
    ) -> Result<DisplayVramLayout, VramError> {
        let layout = self.reconfigure_layout_compacting(vram, res, depth, flicker_filter)?;
        ps2_hal::gs_priv::hw::apply_video_mode(
            res,
            self.flicker_filter,
            self.display_fbp(),
            self.fbw,
            self.psm,
        );
        Ok(layout)
    }

    /// Updates GS `DISPFB2` (and `DISPFB1` when flicker-filtered) to display the newly completed back buffer.
    /// Callers must synchronize graphics DMA and wait for VSync prior to presenting.
    #[cfg(target_arch = "mips")]
    pub fn present_and_swap(&mut self) {
        let show_fbp = self.draw_fbp();
        ps2_hal::gs_priv::hw::set_dispfb(show_fbp, self.fbw, self.psm, self.flicker_filter);
        self.swap();
    }
}

/// 64-bit state-sorting key to minimize GS `TEX0`/`TEXFLUSH` and VU1 microprogram switches:
/// `transparent[63] | vu_slot[48..62] | tex_tbp[24..39] | clut_cbp[0..15]`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct MaterialKey(u64);

impl MaterialKey {
    #[inline]
    pub const fn new(vu_slot: u16, tex_tbp: u16, clut_cbp: u16, transparent: bool) -> Self {
        let bits = ((transparent as u64) << 63)
            | (((vu_slot as u64) & 0x7FFF) << 48)
            | ((tex_tbp as u64) << 24)
            | (clut_cbp as u64);
        Self(bits)
    }

    #[inline]
    pub const fn raw(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawItem {
    pub key: MaterialKey,
    pub mesh_id: u32,
}

impl DrawItem {
    #[inline]
    pub const fn new(key: MaterialKey, mesh_id: u32) -> Self {
        Self { key, mesh_id }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawQueueFull;

/// Fixed-capacity, zero-allocation draw queue sorted by `MaterialKey` before DMA emission.
pub struct DrawQueue<const MAX: usize> {
    items: [DrawItem; MAX],
    len: usize,
}

impl<const MAX: usize> DrawQueue<MAX> {
    pub const fn new() -> Self {
        Self {
            items: [DrawItem {
                key: MaterialKey(0),
                mesh_id: 0,
            }; MAX],
            len: 0,
        }
    }

    /// Initializes `DrawQueue` directly in-place to avoid staging large arrays on the EE stack.
    pub fn init_in_place(dst: &mut core::mem::MaybeUninit<Self>) -> &mut Self {
        dst.write(Self::new())
    }

    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn push(&mut self, item: DrawItem) -> Result<(), DrawQueueFull> {
        if self.len >= MAX {
            return Err(DrawQueueFull);
        }
        self.items[self.len] = item;
        self.len += 1;
        Ok(())
    }

    /// In-place insertion sort (cache-friendly & O(n) for nearly-sorted frame lists, zero stack/heap overhead).
    pub fn sort_by_material(&mut self) {
        let mut i = 1;
        while i < self.len {
            let key_item = self.items[i];
            let mut j = i;
            while j > 0 && self.items[j - 1].key > key_item.key {
                self.items[j] = self.items[j - 1];
                j -= 1;
            }
            self.items[j] = key_item;
            i += 1;
        }
    }

    #[inline]
    pub fn items(&self) -> &[DrawItem] {
        &self.items[..self.len]
    }
}

impl<const MAX: usize> Default for DrawQueue<MAX> {
    fn default() -> Self {
        Self::new()
    }
}