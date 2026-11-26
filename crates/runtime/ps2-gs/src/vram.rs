//! Exact 4 MB PlayStation 2 Graphics Synthesizer (GS) VRAM allocator.
//!
//! Hardware geometry (verified against `ps2tek` / `ps2sdk`):
//! - Total eDRAM VRAM: 4 MB (`4,194,304` bytes)
//! - 512 Pages (8 KB / 2048 32-bit words each) — addressed by `FBP` / `ZBP`
//! - 16,384 Blocks (256 bytes / 64 32-bit words each) — addressed by `TBP0` / `CBP` / `DBP`
//! - `1 page = 32 blocks`

use ps2_formats::PixelStorageMode;
use ps2_hal::gs_priv::FramebufferDepth;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VramError {
    InvalidDimensions,
    OutOfMemory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayVramLayout {
    pub fb0: VramBufferAlloc,
    pub fb1: VramBufferAlloc,
    pub zb: VramBufferAlloc,
    /// `true` when growing the framebuffer/Z-buffer footprint invalidated previously loaded textures.
    pub textures_invalidated: bool,
}

pub const GS_VRAM_BYTES: usize = 4 * 1024 * 1024;
pub const GS_VRAM_PAGE_BYTES: usize = 8 * 1024;
pub const GS_VRAM_BLOCK_BYTES: usize = 256;
pub const GS_VRAM_BLOCKS_PER_PAGE: u16 = 32;
pub const GS_VRAM_TOTAL_PAGES: u16 = 512;
pub const GS_VRAM_TOTAL_BLOCKS: u16 = GS_VRAM_TOTAL_PAGES * GS_VRAM_BLOCKS_PER_PAGE;

/// Page-aligned GS Framebuffer or Z-Buffer allocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VramBufferAlloc {
    /// Base pointer in GS pages (`word_addr / 2048`), ready for `FRAME_1`/`ZBUF_1`/`DISPFB2`.
    pub fbp: u16,
    /// Buffer width in units of 64 pixels (`width / 64`), ready for `FBW`.
    pub fbw: u8,
    pub pages: u16,
    pub psm: PixelStorageMode,
}

/// Block-aligned GS Texture or CLUT allocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VramTextureAlloc {
    /// Base pointer in GS blocks (`word_addr / 64`), ready for `TEX0.TBP0`/`CBP` and `BITBLTBUF.DBP`.
    pub tbp: u16,
    /// Buffer width in units of 64 pixels (`max(1, width / 64)`), ready for `TEX0.TBW` / `DBW`.
    pub tbw: u8,
    pub blocks: u16,
    pub psm: PixelStorageMode,
}

/// Snapshot of GS VRAM utilization (designed to stream to RustedPS2 Studio's 4 MB VRAM Map).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VramUsage {
    pub used_blocks: u16,
    pub pinned_blocks: u16,
    pub total_blocks: u16,
    pub free_bytes: u32,
}

/// Returns `(page_width_px, page_height_px)` for each GS pixel storage format.
const fn page_dimensions(psm: PixelStorageMode) -> (u32, u32) {
    match psm {
        PixelStorageMode::Psmct32 | PixelStorageMode::Psmct24 | PixelStorageMode::Psmz24 => {
            (64, 32)
        }
        PixelStorageMode::Psmct16 | PixelStorageMode::Psmct16s | PixelStorageMode::Psmz16s => {
            (64, 64)
        }
        PixelStorageMode::Psmt8 => (128, 64),
        PixelStorageMode::Psmt4 => (128, 128),
    }
}

/// Returns `(block_width_px, block_height_px)` for each GS pixel storage format.
const fn block_dimensions(psm: PixelStorageMode) -> (u32, u32) {
    match psm {
        PixelStorageMode::Psmct32 | PixelStorageMode::Psmct24 | PixelStorageMode::Psmz24 => (8, 8),
        PixelStorageMode::Psmct16 | PixelStorageMode::Psmct16s | PixelStorageMode::Psmz16s => {
            (16, 8)
        }
        PixelStorageMode::Psmt8 => (16, 16),
        PixelStorageMode::Psmt4 => (32, 16),
    }
}

const fn div_ceil(a: u32, b: u32) -> u32 {
    a.div_ceil(b)
}

/// Deterministic linear GS VRAM allocator with pinned framebuffer watermark for O(1) scene cleanup.
pub struct VramAllocator {
    cursor_blocks: u16,
    pinned_blocks: u16,
}

impl VramAllocator {
    pub const fn new() -> Self {
        Self {
            cursor_blocks: 0,
            pinned_blocks: 0,
        }
    }

    fn align_cursor_to_page(&mut self) -> Option<u16> {
        let rem = self.cursor_blocks % GS_VRAM_BLOCKS_PER_PAGE;
        if rem != 0 {
            let next = self
                .cursor_blocks
                .checked_add(GS_VRAM_BLOCKS_PER_PAGE - rem)?;
            if next > GS_VRAM_TOTAL_BLOCKS {
                return None;
            }
            self.cursor_blocks = next;
        }
        Some(self.cursor_blocks / GS_VRAM_BLOCKS_PER_PAGE)
    }

    /// Allocates a page-aligned framebuffer in VRAM.
    pub fn alloc_framebuffer(
        &mut self,
        width: u16,
        height: u16,
        psm: PixelStorageMode,
    ) -> Option<VramBufferAlloc> {
        let (pw, ph) = page_dimensions(psm);
        let pages_u32 = div_ceil(width as u32, pw) * div_ceil(height as u32, ph);
        let pages = u16::try_from(pages_u32).ok()?;
        let blocks = pages.checked_mul(GS_VRAM_BLOCKS_PER_PAGE)?;

        let saved_cursor = self.cursor_blocks;
        let fbp = self.align_cursor_to_page()?;
        let end = self.cursor_blocks.checked_add(blocks)?;
        if end > GS_VRAM_TOTAL_BLOCKS {
            self.cursor_blocks = saved_cursor;
            return None;
        }
        self.cursor_blocks = end;
        let fbw = div_ceil(width as u32, 64).max(1) as u8;
        Some(VramBufferAlloc {
            fbp,
            fbw,
            pages,
            psm,
        })
    }

    /// Allocates a page-aligned Z-Buffer in VRAM.
    pub fn alloc_zbuffer(
        &mut self,
        width: u16,
        height: u16,
        psm: PixelStorageMode,
    ) -> Option<VramBufferAlloc> {
        self.alloc_framebuffer(width, height, psm)
    }

    /// Allocates a block-aligned texture region in VRAM.
    pub fn alloc_texture(
        &mut self,
        width: u16,
        height: u16,
        psm: PixelStorageMode,
    ) -> Option<VramTextureAlloc> {
        let (bw, bh) = block_dimensions(psm);
        let blocks_u32 = div_ceil(width as u32, bw) * div_ceil(height as u32, bh);
        let blocks = u16::try_from(blocks_u32).ok()?;
        let end = self.cursor_blocks.checked_add(blocks)?;
        if end > GS_VRAM_TOTAL_BLOCKS {
            return None;
        }
        let tbp = self.cursor_blocks;
        self.cursor_blocks = end;
        let tbw = div_ceil(width as u32, 64).max(1) as u8;
        Some(VramTextureAlloc {
            tbp,
            tbw,
            blocks,
            psm,
        })
    }

    /// Allocates a block-aligned CLUT palette in VRAM (16 entries for `PSMT4`, 256 entries for `PSMT8`).
    pub fn alloc_clut(
        &mut self,
        entries: u16,
        cpsm: PixelStorageMode,
    ) -> Option<VramTextureAlloc> {
        let bytes_per_entry: u32 = match cpsm {
            PixelStorageMode::Psmct32 => 4,
            PixelStorageMode::Psmct16 | PixelStorageMode::Psmct16s => 2,
            _ => return None,
        };
        let total_bytes = (entries as u32) * bytes_per_entry;
        let blocks = u16::try_from(div_ceil(total_bytes, GS_VRAM_BLOCK_BYTES as u32)).ok()?;
        let end = self.cursor_blocks.checked_add(blocks)?;
        if end > GS_VRAM_TOTAL_BLOCKS {
            return None;
        }
        let cbp = self.cursor_blocks;
        self.cursor_blocks = end;
        Some(VramTextureAlloc {
            tbp: cbp,
            tbw: 1,
            blocks,
            psm: cpsm,
        })
    }

    /// Pins all allocations made so far (typically FB0 + FB1 + Z-Buffer) so `reset_textures()` preserves them.
    pub fn pin_current_watermark(&mut self) {
        self.pinned_blocks = self.cursor_blocks;
    }

    /// Reclaims all texture/CLUT allocations above the pinned framebuffer watermark in O(1).
    pub fn reset_textures(&mut self) {
        self.cursor_blocks = self.pinned_blocks;
    }

    /// Recomputes `FB0 + FB1 + Z-Buffer` regions safely for a runtime resolution or depth change.
    ///
    /// - Validates dimensions and 4 MB bounds atomically before mutating allocator state.
    /// - Preserves post-FB textures when shrinking if possible, and flags `textures_invalidated`
    ///   whenever growing display buffers overlaps existing scene textures.
    pub fn reconfigure_display(
        &mut self,
        width: u16,
        height: u16,
        depth: FramebufferDepth,
    ) -> Result<DisplayVramLayout, VramError> {
        if width == 0 || height == 0 {
            return Err(VramError::InvalidDimensions);
        }
        let mut sim = Self::new();
        let fb0 = sim
            .alloc_framebuffer(width, height, depth.fb_psm())
            .ok_or(VramError::OutOfMemory)?;
        let fb1 = sim
            .alloc_framebuffer(width, height, depth.fb_psm())
            .ok_or(VramError::OutOfMemory)?;
        let zb = sim
            .alloc_zbuffer(width, height, depth.zb_psm())
            .ok_or(VramError::OutOfMemory)?;
        let new_pinned_blocks = sim.cursor_blocks;

        let had_textures = self.cursor_blocks > self.pinned_blocks;
        let textures_invalidated = if had_textures && new_pinned_blocks > self.pinned_blocks {
            self.pinned_blocks = new_pinned_blocks;
            self.cursor_blocks = new_pinned_blocks;
            true
        } else if had_textures {
            self.pinned_blocks = new_pinned_blocks;
            false
        } else {
            self.pinned_blocks = new_pinned_blocks;
            self.cursor_blocks = new_pinned_blocks;
            false
        };

        Ok(DisplayVramLayout {
            fb0,
            fb1,
            zb,
            textures_invalidated,
        })
    }

    #[inline]
    pub const fn used_pages(&self) -> u16 {
        self.cursor_blocks.div_ceil(GS_VRAM_BLOCKS_PER_PAGE)
    }

    #[inline]
    pub const fn usage(&self) -> VramUsage {
        let free_blocks = GS_VRAM_TOTAL_BLOCKS.saturating_sub(self.cursor_blocks);
        VramUsage {
            used_blocks: self.cursor_blocks,
            pinned_blocks: self.pinned_blocks,
            total_blocks: GS_VRAM_TOTAL_BLOCKS,
            free_bytes: (free_blocks as u32) * (GS_VRAM_BLOCK_BYTES as u32),
        }
    }
}

impl Default for VramAllocator {
    fn default() -> Self {
        Self::new()
    }
}
