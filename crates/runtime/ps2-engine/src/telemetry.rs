//! Unified hardware memory telemetry (EE Main RAM, GS VRAM, SPU2 RAM, Scratchpad).

use ps2_gs::vram::{VramAllocator, GS_VRAM_BLOCK_BYTES, GS_VRAM_BYTES};
use ps2_hal::mem::{EeMemoryLayout, EE_SCRATCHPAD_BYTES};
use ps2_io::spu2::{Spu2Manager, SPU2_RAM_TOTAL_BYTES};

/// Snapshot of live PlayStation 2 memory capacities and free headroom across all subsystems.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryStats {
    pub ee_total_bytes: usize,
    pub ee_static_bytes: usize,
    pub ee_heap_free_bytes: usize,
    pub ee_stack_used_bytes: usize,
    pub ee_stack_free_bytes: usize,
    pub ee_free_bytes: usize,
    pub vram_total_bytes: u32,
    pub vram_used_bytes: u32,
    pub vram_pinned_bytes: u32,
    pub vram_free_bytes: u32,
    pub spu2_total_bytes: u32,
    pub spu2_free_bytes: u32,
    pub scratchpad_total_bytes: usize,
    pub scratchpad_used_bytes: usize,
}

impl MemoryStats {
    /// Collects live telemetry from linker symbols / `$sp`, `VramAllocator`, and `Spu2Manager`.
    pub fn collect(
        dynamic_ee_used: usize,
        scratchpad_used: usize,
        vram: &VramAllocator,
        spu2: &Spu2Manager,
    ) -> Self {
        let ee = EeMemoryLayout::current();
        let vu = vram.usage();
        let vram_used_bytes = (vu.used_blocks as u32) * (GS_VRAM_BLOCK_BYTES as u32);
        let vram_pinned_bytes = (vu.pinned_blocks as u32) * (GS_VRAM_BLOCK_BYTES as u32);
        Self {
            ee_total_bytes: ee.total_ram_bytes,
            ee_static_bytes: ee.static_used_bytes(),
            ee_heap_free_bytes: ee.heap_free_bytes(dynamic_ee_used),
            ee_stack_used_bytes: ee.stack_used_bytes(),
            ee_stack_free_bytes: ee.stack_free_bytes(),
            ee_free_bytes: ee.ee_free_bytes(dynamic_ee_used),
            vram_total_bytes: GS_VRAM_BYTES as u32,
            vram_used_bytes,
            vram_pinned_bytes,
            vram_free_bytes: vu.free_bytes,
            spu2_total_bytes: SPU2_RAM_TOTAL_BYTES,
            spu2_free_bytes: spu2.free_ram_bytes(),
            scratchpad_total_bytes: EE_SCRATCHPAD_BYTES,
            scratchpad_used_bytes: scratchpad_used.min(EE_SCRATCHPAD_BYTES),
        }
    }

    #[inline]
    pub const fn ee_total_kb(&self) -> usize {
        self.ee_total_bytes / 1024
    }

    #[inline]
    pub fn ee_total_mb(&self) -> f32 {
        (self.ee_total_bytes as f32) / (1024.0 * 1024.0)
    }

    #[inline]
    pub const fn ee_free_kb(&self) -> usize {
        self.ee_free_bytes / 1024
    }

    #[inline]
    pub fn ee_free_mb(&self) -> f32 {
        (self.ee_free_bytes as f32) / (1024.0 * 1024.0)
    }

    #[inline]
    pub const fn ee_used_kb(&self) -> usize {
        self.ee_total_bytes.saturating_sub(self.ee_free_bytes) / 1024
    }

    #[inline]
    pub const fn vram_free_kb(&self) -> u32 {
        self.vram_free_bytes / 1024
    }

    #[inline]
    pub const fn vram_used_kb(&self) -> u32 {
        self.vram_used_bytes / 1024
    }

    #[inline]
    pub const fn spu2_free_kb(&self) -> u32 {
        self.spu2_free_bytes / 1024
    }

    #[inline]
    pub const fn scratchpad_free_bytes(&self) -> usize {
        self.scratchpad_total_bytes
            .saturating_sub(self.scratchpad_used_bytes)
    }
}
