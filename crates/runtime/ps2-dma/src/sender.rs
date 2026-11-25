//! Hardware EE DMAC channel dispatchers for Path 1 (`VIF1`), Path 2 (`VIF1 DIRECT`),
//! and Path 3 (`GIF`) transfers.

#[cfg(target_arch = "mips")]
pub mod hw {
    use ps2_formats::Qword;
    use ps2_hal::dmac::{
        self, CHCR_OFFSET, CHCR_SEND_CHAIN, CHCR_SEND_NORMAL, D1_VIF1_BASE, D2_GIF_BASE,
        MADR_OFFSET, QWC_OFFSET, TADR_OFFSET,
    };
    use ps2_hal::mmio;
    use ps2_hal::syscall::{flush_cache, CacheOp};

    /// Dispatches a Source-Chain DMA packet to **Channel 1 (`VIF1`)** — Path 1 (VU1) and Path 2 (DIRECT).
    pub fn send_vif1_chain(chain: &[Qword]) {
        if chain.is_empty() {
            return;
        }
        dmac::hw::wait_channel(D1_VIF1_BASE);
        flush_cache(CacheOp::WritebackDcache);
        let tadr = mmio::to_dma_phys_addr(chain.as_ptr() as usize);
        unsafe {
            mmio::write_u32(D1_VIF1_BASE + QWC_OFFSET, 0);
            mmio::write_u32(D1_VIF1_BASE + TADR_OFFSET, tadr);
            mmio::write_u32(D1_VIF1_BASE + CHCR_OFFSET, CHCR_SEND_CHAIN);
        }
    }

    /// Dispatches a Source-Chain DMA packet to **Channel 2 (`GIF`)** — Path 3 (textures / direct GS).
    pub fn send_gif_chain(chain: &[Qword]) {
        if chain.is_empty() {
            return;
        }
        dmac::hw::wait_channel(D2_GIF_BASE);
        flush_cache(CacheOp::WritebackDcache);
        let tadr = mmio::to_dma_phys_addr(chain.as_ptr() as usize);
        unsafe {
            mmio::write_u32(D2_GIF_BASE + QWC_OFFSET, 0);
            mmio::write_u32(D2_GIF_BASE + TADR_OFFSET, tadr);
            mmio::write_u32(D2_GIF_BASE + CHCR_OFFSET, CHCR_SEND_CHAIN);
        }
    }

    /// Dispatches a Normal-mode DMA packet to **Channel 2 (`GIF`)** — Path 3.
    pub fn send_gif_normal(qwords: &[Qword]) {
        if qwords.is_empty() {
            return;
        }
        dmac::hw::wait_channel(D2_GIF_BASE);
        flush_cache(CacheOp::WritebackDcache);
        let madr = mmio::to_dma_phys_addr(qwords.as_ptr() as usize);
        unsafe {
            mmio::write_u32(D2_GIF_BASE + MADR_OFFSET, madr);
            mmio::write_u32(D2_GIF_BASE + QWC_OFFSET, qwords.len() as u32);
            mmio::write_u32(D2_GIF_BASE + CHCR_OFFSET, CHCR_SEND_NORMAL);
        }
    }

    /// Waits for both VIF1 (Ch1) and GIF (Ch2) DMA channels to finish.
    pub fn sync_all_graphics_dma() {
        dmac::hw::wait_channel(D1_VIF1_BASE);
        dmac::hw::wait_channel(D2_GIF_BASE);
    }
}
