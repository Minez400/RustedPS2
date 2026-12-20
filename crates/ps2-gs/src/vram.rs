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
    /// `true` when growing (or compacting) the framebuffer/Z-buffer footprint invalidated previously loaded textures.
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

/// GS hardware block layout inside a single page for `PSMCT32` / `PSMCT24` / `PSMZ24` (`8x4` blocks)
/// and `PSMT8` (`8x4` blocks of `16x16` px).
const BLOCK_ORDER_8X4: [[u8; 8]; 4] = [
    [0, 1, 4, 5, 16, 17, 20, 21],
    [2, 3, 6, 7, 18, 19, 22, 23],
    [8, 9, 12, 13, 24, 25, 28, 29],
    [10, 11, 14, 15, 26, 27, 30, 31],
];

/// GS hardware block layout inside a single page for `PSMCT16` and `PSMT4` (`4x8` blocks).
const BLOCK_ORDER_4X8_CT16: [[u8; 4]; 8] = [
    [0, 2, 8, 10],
    [1, 3, 9, 11],
    [4, 6, 12, 14],
    [5, 7, 13, 15],
    [16, 18, 24, 26],
    [17, 19, 25, 27],
    [20, 22, 28, 30],
    [21, 23, 29, 31],
];

/// GS hardware block layout inside a single page for `PSMCT16S` (`4x8` blocks).
const BLOCK_ORDER_4X8_CT16S: [[u8; 4]; 8] = [
    [0, 2, 16, 18],
    [1, 3, 17, 19],
    [8, 10, 24, 26],
    [9, 11, 25, 27],
    [4, 6, 20, 22],
    [5, 7, 21, 23],
    [12, 14, 28, 30],
    [13, 15, 29, 31],
];

/// GS hardware inverted Z-buffer block layout for `PSMZ32` / `PSMZ24` (`8x4` blocks; `(0,0)` starts at block 24).
const BLOCK_ORDER_8X4_Z: [[u8; 8]; 4] = [
    [24, 25, 28, 29, 8, 9, 12, 13],
    [26, 27, 30, 31, 10, 11, 14, 15],
    [16, 17, 20, 21, 0, 1, 4, 5],
    [18, 19, 22, 23, 2, 3, 6, 7],
];

/// GS hardware inverted Z-buffer block layout for `PSMZ16S` (`4x8` blocks; `(0,0)` starts at block 24).
const BLOCK_ORDER_4X8_Z16S: [[u8; 4]; 8] = [
    [24, 26, 8, 10],
    [25, 27, 9, 11],
    [16, 18, 0, 2],
    [17, 19, 1, 3],
    [28, 30, 12, 14],
    [29, 31, 13, 15],
    [20, 22, 4, 6],
    [21, 23, 5, 7],
];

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

/// Computes the highest block offset + 1 touched inside a single GS page by a `bx x by` block region.
const fn page_local_block_span(bx: u32, by: u32, psm: PixelStorageMode) -> u32 {
    let mut max_blk = 0u8;
    let mut y = 0usize;
    match psm {
        PixelStorageMode::Psmct32 | PixelStorageMode::Psmct24 | PixelStorageMode::Psmt8 => {
            let max_y = if by > 4 { 4 } else { by as usize };
            let max_x = if bx > 8 { 8 } else { bx as usize };
            while y < max_y {
                let mut x = 0usize;
                while x < max_x {
                    let b = BLOCK_ORDER_8X4[y][x];
                    if b > max_blk {
                        max_blk = b;
                    }
                    x += 1;
                }
                y += 1;
            }
        }
        PixelStorageMode::Psmz24 => {
            let max_y = if by > 4 { 4 } else { by as usize };
            let max_x = if bx > 8 { 8 } else { bx as usize };
            while y < max_y {
                let mut x = 0usize;
                while x < max_x {
                    let b = BLOCK_ORDER_8X4_Z[y][x];
                    if b > max_blk {
                        max_blk = b;
                    }
                    x += 1;
                }
                y += 1;
            }
        }
        PixelStorageMode::Psmct16 | PixelStorageMode::Psmt4 => {
            let max_y = if by > 8 { 8 } else { by as usize };
            let max_x = if bx > 4 { 4 } else { bx as usize };
            while y < max_y {
                let mut x = 0usize;
                while x < max_x {
                    let b = BLOCK_ORDER_4X8_CT16[y][x];
                    if b > max_blk {
                        max_blk = b;
                    }
                    x += 1;
                }
                y += 1;
            }
        }
        PixelStorageMode::Psmct16s => {
            let max_y = if by > 8 { 8 } else { by as usize };
            let max_x = if bx > 4 { 4 } else { bx as usize };
            while y < max_y {
                let mut x = 0usize;
                while x < max_x {
                    let b = BLOCK_ORDER_4X8_CT16S[y][x];
                    if b > max_blk {
                        max_blk = b;
                    }
                    x += 1;
                }
                y += 1;
            }
        }
        PixelStorageMode::Psmz16s => {
            let max_y = if by > 8 { 8 } else { by as usize };
            let max_x = if bx > 4 { 4 } else { bx as usize };
            while y < max_y {
                let mut x = 0usize;
                while x < max_x {
                    let b = BLOCK_ORDER_4X8_Z16S[y][x];
                    if b > max_blk {
                        max_blk = b;
                    }
                    x += 1;
                }
                y += 1;
            }
        }
    }
    (max_blk as u32) + 1
}

/// Computes exact GS hardware block span for a texture so wide/short textures never overlap neighbors.
const fn texture_block_span(width: u16, height: u16, psm: PixelStorageMode) -> u32 {
    let (pw, ph) = page_dimensions(psm);
    let (bw, bh) = block_dimensions(psm);
    let w = width as u32;
    let h = height as u32;
    let pages_x = div_ceil(w, pw);
    let pages_y = div_ceil(h, ph);
    if pages_x == 1 && pages_y == 1 {
        let bx = div_ceil(w, bw);
        let by = div_ceil(h, bh);
        page_local_block_span(bx, by, psm)
    } else {
        let rem_w = w - (pages_x - 1) * pw;
        let rem_h = h - (pages_y - 1) * ph;
        let last_bx = div_ceil(rem_w, bw);
        let last_by = div_ceil(rem_h, bh);
        let full_pages = (pages_y * pages_x) - 1;
        full_pages * (GS_VRAM_BLOCKS_PER_PAGE as u32) + page_local_block_span(last_bx, last_by, psm)
    }
}

/// Deterministic linear GS VRAM allocator with pinned framebuffer watermark for O(1) scene cleanup.
pub struct VramAllocator {
    cursor_blocks: u16,
    pinned_blocks: u16,
    display_blocks: u16,
}

impl VramAllocator {
    pub const fn new() -> Self {
        Self {
            cursor_blocks: 0,
            pinned_blocks: 0,
            display_blocks: 0,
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
        if width == 0 || height == 0 {
            return None;
        }
        let fbw_u32 = div_ceil(width as u32, 64).max(1);
        if fbw_u32 > 63 {
            return None;
        }
        let fbw = fbw_u32 as u8;
        let (pw, ph) = page_dimensions(psm);
        let pages_u32 = div_ceil(width as u32, pw) * div_ceil(height as u32, ph);
        let pages = u16::try_from(pages_u32).ok()?;
        let blocks = pages.checked_mul(GS_VRAM_BLOCKS_PER_PAGE)?;

        let saved_cursor = self.cursor_blocks;
        let is_contiguous_display = saved_cursor == self.display_blocks;
        let fbp = self.align_cursor_to_page()?;
        let end = self.cursor_blocks.checked_add(blocks)?;
        if end > GS_VRAM_TOTAL_BLOCKS {
            self.cursor_blocks = saved_cursor;
            return None;
        }
        self.cursor_blocks = end;
        if is_contiguous_display {
            self.display_blocks = end;
            if self.pinned_blocks < end {
                self.pinned_blocks = end;
            }
        }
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

    /// Allocates a block-aligned texture region in VRAM respecting GS page swizzle span.
    pub fn alloc_texture(
        &mut self,
        width: u16,
        height: u16,
        psm: PixelStorageMode,
    ) -> Option<VramTextureAlloc> {
        if width == 0 || height == 0 {
            return None;
        }
        let mut tbw_u32 = div_ceil(width as u32, 64).max(1);
        // GS hardware requires even TBW (>= 2) for PSMT8/PSMT4 so vertical page stride (TBW >> 1) is non-zero.
        if matches!(psm, PixelStorageMode::Psmt8 | PixelStorageMode::Psmt4) {
            tbw_u32 = (tbw_u32 + 1) & !1;
        }
        if tbw_u32 > 63 {
            return None;
        }
        let tbw = tbw_u32 as u8;
        let blocks_u32 = texture_block_span(width, height, psm);
        let blocks = u16::try_from(blocks_u32).ok()?;
        let end = self.cursor_blocks.checked_add(blocks)?;
        if end > GS_VRAM_TOTAL_BLOCKS {
            return None;
        }
        let tbp = self.cursor_blocks;
        self.cursor_blocks = end;
        Some(VramTextureAlloc {
            tbp,
            tbw,
            blocks,
            psm,
        })
    }

    /// Allocates a block-aligned CLUT palette in VRAM (16 entries for `PSMT4`, 256 entries for `PSMT8`).
    pub fn alloc_clut(&mut self, entries: u16, cpsm: PixelStorageMode) -> Option<VramTextureAlloc> {
        if entries == 0 {
            return None;
        }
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
        self.cursor_blocks = self.pinned_blocks.max(self.display_blocks);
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
        self.reconfigure_display_inner(width, height, depth, false)
    }

    /// Same as [`Self::reconfigure_display`], but compacts `cursor_blocks` down to the new
    /// framebuffer watermark when shrinking so freed VRAM is immediately reclaimed (caller reloads textures).
    pub fn reconfigure_display_compacting(
        &mut self,
        width: u16,
        height: u16,
        depth: FramebufferDepth,
    ) -> Result<DisplayVramLayout, VramError> {
        self.reconfigure_display_inner(width, height, depth, true)
    }

    fn reconfigure_display_inner(
        &mut self,
        width: u16,
        height: u16,
        depth: FramebufferDepth,
        compact_on_shrink: bool,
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
        let new_display_blocks = sim.cursor_blocks;

        // Distinguish user/scene textures (`cursor > pinned`) from pinned built-in system textures (`pinned > display`).
        let has_user_textures = self.cursor_blocks > self.pinned_blocks;
        let has_system_textures = self.pinned_blocks > self.display_blocks;

        let textures_invalidated = if !has_user_textures {
            if new_display_blocks != self.display_blocks {
                self.display_blocks = new_display_blocks;
                self.pinned_blocks = new_display_blocks;
                self.cursor_blocks = new_display_blocks;
                // Re-upload built-in system textures whenever display footprint changes (grow or shrink)
                // so shrinking (e.g. 32-bit -> 16-bit) immediately reclaims freed VRAM.
                has_system_textures
            } else {
                false
            }
        } else if new_display_blocks > self.display_blocks || compact_on_shrink {
            self.display_blocks = new_display_blocks;
            self.pinned_blocks = new_display_blocks;
            self.cursor_blocks = new_display_blocks;
            true
        } else {
            // Preserve live system + user textures above `self.display_blocks` and keep watermarks
            // intact so `reset_textures()` cannot drop system textures and a later
            // `reconfigure_display_compacting()` still reclaims the gap cleanly.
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
    pub const fn cursor_blocks(&self) -> u16 {
        self.cursor_blocks
    }

    #[inline]
    pub const fn free_blocks(&self) -> u16 {
        GS_VRAM_TOTAL_BLOCKS.saturating_sub(self.cursor_blocks)
    }

    /// Rewinds the linear cursor to a previously saved watermark (must be `>= pinned_blocks`).
    #[inline]
    pub fn restore_cursor(&mut self, saved_blocks: u16) {
        if saved_blocks >= self.pinned_blocks && saved_blocks <= self.cursor_blocks {
            self.cursor_blocks = saved_blocks;
        }
    }

    /// Advances the linear cursor to the next 32-block GS page boundary if room remains.
    #[inline]
    pub fn align_to_page(&mut self) -> Option<u16> {
        self.align_cursor_to_page()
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
