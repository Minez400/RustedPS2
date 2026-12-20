//! Hardware EE DMAC channel dispatchers for Path 1 (`VIF1`), Path 2 (`VIF1 DIRECT`),
//! and Path 3 (`GIF`) transfers (`#![forbid(unsafe_code)]` — delegates safely to `ps2_hal::dmac::hw`).

#[cfg(target_arch = "mips")]
pub mod hw {
    use ps2_formats::Qword;
    use ps2_hal::dmac::{self, D1_VIF1_BASE, D2_GIF_BASE};

    /// Dispatches a Source-Chain DMA packet to **Channel 1 (`VIF1`)** — Path 1 (VU1) and Path 2 (DIRECT).
    /// Waits for channel completion so stack-local chains cannot suffer DMA Use-After-Free.
    #[inline]
    pub fn send_vif1_chain(chain: &[Qword]) {
        dmac::hw::send_vif1_chain(chain);
    }

    /// Dispatches a Source-Chain DMA packet to **Channel 2 (`GIF`)** — Path 3 (textures / direct GS).
    /// Waits for channel completion so stack-local chains cannot suffer DMA Use-After-Free.
    #[inline]
    pub fn send_gif_chain(chain: &[Qword]) {
        dmac::hw::send_gif_chain(chain);
    }

    /// Dispatches a Normal-mode DMA packet to **Channel 2 (`GIF`)** — Path 3.
    #[inline]
    pub fn send_gif_normal(qwords: &[Qword]) {
        dmac::hw::send_gif_normal(qwords);
    }

    /// Double-buffered asynchronous Path 3 (`GIF`) transfer via UCAB (`0x3000_0000`).
    /// Eliminates `FlushCache(0)` D-Cache thrashing and lets EE overlap packet building with GIF DMA.
    #[inline]
    pub fn send_gif_async_ucab(qwords: &[Qword]) {
        dmac::hw::send_gif_async_ucab(qwords);
    }

    /// Waits for both VIF1 (Ch1) and GIF (Ch2) DMA channels to finish.
    #[inline]
    pub fn sync_all_graphics_dma() {
        dmac::hw::wait_channel(D1_VIF1_BASE);
        dmac::hw::wait_channel(D2_GIF_BASE);
    }
}
