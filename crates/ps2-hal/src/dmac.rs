//! Emotion Engine DMAC registers and 128-bit DMAtag builders.
//! Verified against `ps2tek` and `ps2sdk/ee/dma/include/dma_tags.h`.

use ps2_formats::Qword;

pub const D_CTRL: usize = 0x1000_E000;
pub const D_STAT: usize = 0x1000_E010;
pub const D_PCR: usize = 0x1000_E020;
pub const D_SQWC: usize = 0x1000_E030;
pub const D_RBSR: usize = 0x1000_E040;
pub const D_RBOR: usize = 0x1000_E050;
pub const D_STADR: usize = 0x1000_E060;
pub const D_ENABLEW: usize = 0x1000_F590;

pub const D0_VIF0_BASE: usize = 0x1000_8000;
pub const D1_VIF1_BASE: usize = 0x1000_9000;
pub const D2_GIF_BASE: usize = 0x1000_A000;
pub const D3_FROM_IPU_BASE: usize = 0x1000_B000;
pub const D4_TO_IPU_BASE: usize = 0x1000_B400;
pub const D5_SIF0_BASE: usize = 0x1000_C000;
pub const D6_SIF1_BASE: usize = 0x1000_C400;
pub const D7_SIF2_BASE: usize = 0x1000_C800;
pub const D8_FROM_SPR_BASE: usize = 0x1000_D000;
pub const D9_TO_SPR_BASE: usize = 0x1000_D400;

/// Descriptor for each of the 10 Emotion Engine DMAC channels (`0..=9`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DmacChannelDesc {
    pub ch: u8,
    pub base: usize,
    /// `false` for channels that lack a hardware `TADR` (`+0x30`) register (`FROM_IPU`, `SIF0`, `SIF2`).
    pub has_tadr: bool,
}

/// All 10 EE DMAC channels in diagnostic priority order (SIF/GIF/VIF first).
pub const EE_DMAC_CHANNELS: [DmacChannelDesc; 10] = [
    DmacChannelDesc { ch: 5, base: D5_SIF0_BASE, has_tadr: false },
    DmacChannelDesc { ch: 6, base: D6_SIF1_BASE, has_tadr: true },
    DmacChannelDesc { ch: 2, base: D2_GIF_BASE, has_tadr: true },
    DmacChannelDesc { ch: 1, base: D1_VIF1_BASE, has_tadr: true },
    DmacChannelDesc { ch: 0, base: D0_VIF0_BASE, has_tadr: true },
    DmacChannelDesc { ch: 3, base: D3_FROM_IPU_BASE, has_tadr: false },
    DmacChannelDesc { ch: 4, base: D4_TO_IPU_BASE, has_tadr: true },
    DmacChannelDesc { ch: 7, base: D7_SIF2_BASE, has_tadr: false },
    DmacChannelDesc { ch: 8, base: D8_FROM_SPR_BASE, has_tadr: true },
    DmacChannelDesc { ch: 9, base: D9_TO_SPR_BASE, has_tadr: true },
];

/// Validates an EE DMAC `MADR`/`TADR` hardware register value against EE RAM (`ram_bytes`) and Scratchpad.
/// EE DMAC encodes Scratchpad via bit 31 (`0x8000_0000 | offset` with `offset < 0x4000`).
#[inline]
pub const fn is_valid_ee_dma_addr(addr: u32, ram_bytes: u32) -> bool {
    if (addr & 0x8000_0000) != 0 {
        (addr & 0x7FFF_FFFF) < 0x4000
    } else {
        addr < ram_bytes
    }
}

pub const CHCR_OFFSET: usize = 0x00;
pub const MADR_OFFSET: usize = 0x10;
pub const QWC_OFFSET: usize = 0x20;
pub const TADR_OFFSET: usize = 0x30;

/// `CHCR.DIR = 1` (from memory), `MOD = 0` (normal), `STR = 1` (start transfer).
pub const CHCR_SEND_NORMAL: u32 = 0x0000_0101;
/// `CHCR.DIR = 1` (from memory), `MOD = 1` (chain), `STR = 1` (start transfer).
pub const CHCR_SEND_CHAIN: u32 = 0x0000_0105;
/// `CHCR.STR` active bit (bit 8).
pub const CHCR_STR_BIT: u32 = 1 << 8;

/// Source-chain DMA tag IDs (`ps2sdk` `DMA_TAG_*` bits 28..30).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmaTagId {
    Refe = 0,
    Cnt = 1,
    Next = 2,
    Ref = 3,
    Refs = 4,
    Call = 5,
    Ret = 6,
    End = 7,
}

/// 128-bit aligned EE DMA Chain Tag.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DmaTag(Qword);

impl DmaTag {
    #[inline]
    pub const fn new(id: DmaTagId, qwc: u16, addr: u32, irq: bool, spr: bool) -> Self {
        let lo = (qwc as u64)
            | (((id as u64) & 0x7) << 28)
            | ((irq as u64) << 31)
            | (((addr as u64) & 0x7FFF_FFFF) << 32)
            | ((spr as u64) << 63);
        Self(Qword::from_u64_pair(lo, 0))
    }

    #[inline]
    pub const fn cnt(qwc: u16) -> Self {
        Self::new(DmaTagId::Cnt, qwc, 0, false, false)
    }

    #[inline]
    pub const fn reference(qwc: u16, phys_addr: u32) -> Self {
        Self::new(DmaTagId::Ref, qwc, phys_addr, false, false)
    }

    #[inline]
    pub const fn end(qwc: u16) -> Self {
        Self::new(DmaTagId::End, qwc, 0, false, false)
    }

    #[inline]
    pub const fn as_qword(self) -> Qword {
        self.0
    }
}

/// Snapshot of DMAC registers captured immediately on a Bus Error (`BEIS`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DmacBusErrorSnapshot {
    pub d_stat: u32,
    pub d_ctrl: u32,
    pub fault_ch_idx: u8,
    pub fault_ch_chcr: u32,
    pub fault_ch_madr: u32,
    pub fault_ch_tadr: u32,
    pub fault_ch_qwc: u32,
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use ps2_formats::Qword;

    use super::*;
    use crate::critical::CriticalCell;
    use crate::mmio;
    use crate::syscall::{ee_sync, flush_cache, spin_nops, CacheOp};

    /// Captures DMAC `D_STAT`/`D_CTRL` and scans channels for the faulting `MADR`/`TADR` (safe wrapper).
    pub fn snapshot_bus_error(ram_bytes: u32) -> DmacBusErrorSnapshot {
        let mut snap = DmacBusErrorSnapshot {
            d_stat: unsafe { mmio::read_u32(D_STAT) },
            d_ctrl: unsafe { mmio::read_u32(D_CTRL) },
            fault_ch_idx: 0xFF,
            ..DmacBusErrorSnapshot::default()
        };
        for desc in &EE_DMAC_CHANNELS {
            let chcr = unsafe { mmio::read_u32(desc.base + CHCR_OFFSET) };
            let madr = unsafe { mmio::read_u32(desc.base + MADR_OFFSET) };
            let qwc = unsafe { mmio::read_u32(desc.base + QWC_OFFSET) };
            let tadr = if desc.has_tadr {
                unsafe { mmio::read_u32(desc.base + TADR_OFFSET) }
            } else {
                0
            };
            let active = (chcr & CHCR_STR_BIT) != 0;
            let madr_bad = madr != 0 && !is_valid_ee_dma_addr(madr, ram_bytes);
            let tadr_bad = desc.has_tadr && tadr != 0 && !is_valid_ee_dma_addr(tadr, ram_bytes);
            if active || madr_bad || tadr_bad {
                snap.fault_ch_idx = desc.ch;
                snap.fault_ch_chcr = chcr;
                snap.fault_ch_madr = madr;
                snap.fault_ch_tadr = tadr;
                snap.fault_ch_qwc = qwc;
                if madr_bad || tadr_bad {
                    break;
                }
            }
        }
        snap
    }

    /// Suspends the EE DMAC, stops all 10 hardware channels (`0..=9`) so no faulting/in-flight
    /// transfer (e.g. `SIF0` BUSERR) can re-fire when `D_CTRL=1`, and clears all `D_STAT` flags.
    pub fn quiesce_all_channels() {
        unsafe {
            // Suspend DMAC (`D_ENABLEW` bit 16 = 1) and disable master switch before resetting channels.
            mmio::write_u32(D_ENABLEW, 0x0001_0000);
            mmio::write_u32(D_CTRL, 0);
            for ch in &EE_DMAC_CHANNELS {
                mmio::write_u32(ch.base + CHCR_OFFSET, 0);
                mmio::write_u32(ch.base + QWC_OFFSET, 0);
                mmio::write_u32(ch.base + MADR_OFFSET, 0);
                if ch.has_tadr {
                    mmio::write_u32(ch.base + TADR_OFFSET, 0);
                }
            }
            // Clear channel status + BEIS (bits 0..15) without toggling interrupt masks (bits 16..25).
            mmio::write_u32(D_STAT, 0x0000_FFFF);
        }
    }

    /// Resets VIF1/GIF DMA channels, resets the GIF FIFO, and enables the EE DMAC globally.
    pub fn enable_dmac() {
        use crate::gif::GIF_CTRL;

        unsafe {
            mmio::write_u32(D_CTRL, 0);
            // Clear pending channel interrupt status bits (0..9) without toggling mask bits (16..25)
            mmio::write_u32(D_STAT, 0x0000_03FF);
            mmio::write_u32(D_PCR, 0);
            mmio::write_u32(D_SQWC, 0);
            mmio::write_u32(D_RBSR, 0);
            mmio::write_u32(D_RBOR, 0);
            mmio::write_u32(D_STADR, 0);

            // Reset VIF1 (Ch1) and GIF (Ch2) channel control blocks cleanly
            for base in [D1_VIF1_BASE, D2_GIF_BASE] {
                mmio::write_u32(base + CHCR_OFFSET, 0);
                mmio::write_u32(base + MADR_OFFSET, 0);
                mmio::write_u32(base + QWC_OFFSET, 0);
                mmio::write_u32(base + TADR_OFFSET, 0);
            }

            // Reset GIF FIFO (GIF_CTRL.RST = 1)
            mmio::write_u32(GIF_CTRL, 1);

            // Ensure DMA is not suspended (D_ENABLEW bit 16 = 0) and enable DMAC master switch
            mmio::write_u32(D_ENABLEW, 0);
            mmio::write_u32(D_CTRL, 1);
        }
    }

    /// Waits until a DMA channel finishes (`CHCR.STR == 0`), padded against the R5900 short-loop bug.
    pub fn wait_channel(channel_base: usize) {
        while (unsafe { mmio::read_u32(channel_base + CHCR_OFFSET) } & CHCR_STR_BIT) != 0 {
            spin_nops();
        }
    }

    /// Synchronously sends a Source-Chain DMA packet on **Channel 1 (`VIF1`)** and waits for
    /// completion so borrowed stack slices can never suffer DMA Use-After-Free.
    pub fn send_vif1_chain(chain: &[Qword]) {
        if chain.is_empty() {
            return;
        }
        wait_channel(D1_VIF1_BASE);
        flush_cache(CacheOp::WritebackDcache);
        let tadr = mmio::to_dma_phys_addr(chain.as_ptr() as usize);
        unsafe {
            mmio::write_u32(D1_VIF1_BASE + QWC_OFFSET, 0);
            mmio::write_u32(D1_VIF1_BASE + TADR_OFFSET, tadr);
            mmio::write_u32(D1_VIF1_BASE + CHCR_OFFSET, CHCR_SEND_CHAIN);
        }
        wait_channel(D1_VIF1_BASE);
    }

    /// Synchronously sends a Source-Chain DMA packet on **Channel 2 (`GIF`)** and waits for
    /// completion so borrowed stack slices can never suffer DMA Use-After-Free.
    pub fn send_gif_chain(chain: &[Qword]) {
        if chain.is_empty() {
            return;
        }
        wait_channel(D2_GIF_BASE);
        flush_cache(CacheOp::WritebackDcache);
        let tadr = mmio::to_dma_phys_addr(chain.as_ptr() as usize);
        unsafe {
            mmio::write_u32(D2_GIF_BASE + QWC_OFFSET, 0);
            mmio::write_u32(D2_GIF_BASE + TADR_OFFSET, tadr);
            mmio::write_u32(D2_GIF_BASE + CHCR_OFFSET, CHCR_SEND_CHAIN);
        }
        wait_channel(D2_GIF_BASE);
    }

    /// Synchronously sends a 16-byte aligned slice of quadwords via DMA Path 3 (`D2` -> GIF) in
    /// Normal mode, waiting for completion so borrowed slices never suffer DMA Use-After-Free.
    pub fn send_gif_normal(qwords: &[Qword]) {
        if qwords.is_empty() {
            return;
        }
        flush_cache(CacheOp::WritebackDcache);
        let mut offset = 0usize;
        while offset < qwords.len() {
            let chunk = (qwords.len() - offset).min(u16::MAX as usize);
            wait_channel(D2_GIF_BASE);
            let addr = mmio::to_dma_phys_addr(qwords[offset..].as_ptr() as usize);
            unsafe {
                mmio::write_u32(D2_GIF_BASE + MADR_OFFSET, addr);
                mmio::write_u32(D2_GIF_BASE + QWC_OFFSET, chunk as u32);
                mmio::write_u32(D2_GIF_BASE + CHCR_OFFSET, CHCR_SEND_NORMAL);
            }
            offset += chunk;
        }
        wait_channel(D2_GIF_BASE);
    }

    /// Starts an asynchronous Path 3 (`D2` -> GIF) Normal-mode DMA transfer from an already-coherent
    /// physical address (such as a UCAB `0x3000_0000` double-buffer), issuing `ee_sync()` and
    /// skipping `FlushCache(0)`.
    ///
    /// # Safety
    /// `phys_addr` must be 16-byte aligned, coherent in RAM for `qwc * 16` bytes, and remain
    /// unmodified until `wait_channel(D2_GIF_BASE)` completes.
    pub unsafe fn send_gif_normal_phys_async(phys_addr: u32, qwc: usize) {
        if qwc == 0 {
            return;
        }
        ee_sync();
        let mut offset = 0usize;
        while offset < qwc {
            let chunk = (qwc - offset).min(u16::MAX as usize);
            wait_channel(D2_GIF_BASE);
            let addr = phys_addr.wrapping_add((offset * 16) as u32);
            unsafe {
                mmio::write_u32(D2_GIF_BASE + MADR_OFFSET, addr);
                mmio::write_u32(D2_GIF_BASE + QWC_OFFSET, chunk as u32);
                mmio::write_u32(D2_GIF_BASE + CHCR_OFFSET, CHCR_SEND_NORMAL);
            }
            offset += chunk;
        }
    }

    const ASYNC_GIF_CAP: usize = 2048;

    #[repr(C, align(64))]
    struct GifDmaRing {
        bufs: [[Qword; ASYNC_GIF_CAP]; 2],
        slot: usize,
    }

    static GIF_DMA_RING: crate::critical::CriticalBorrowCell<GifDmaRing> =
        crate::critical::CriticalBorrowCell::new(GifDmaRing {
            bufs: [[Qword::ZERO; ASYNC_GIF_CAP]; 2],
            slot: 0,
        });

    /// Double-buffered asynchronous Path 3 (`GIF`) transfer via UCAB (`0x3000_0000`).
    /// Eliminates `FlushCache(0)` D-Cache thrashing and lets EE overlap packet building with GIF DMA.
    pub fn send_gif_async_ucab(qwords: &[Qword]) {
        if qwords.is_empty() {
            return;
        }
        if qwords.len() > ASYNC_GIF_CAP {
            send_gif_normal(qwords);
            return;
        }
        GIF_DMA_RING.with(|ring| {
            let slot = ring.slot;
            ring.slot = slot ^ 1;
            let dst_base = ring.bufs[slot].as_mut_ptr() as usize;
            // Safety: `GIF_DMA_RING` is exclusively borrowed and `dst_base` is 64B-aligned static EE RAM
            // holding `ASYNC_GIF_CAP >= qwords.len()` quadwords; `send_gif_normal_phys_async` waits for
            // `D2_GIF` before kicking this slot, so the inactive slot is never concurrently read by DMAC.
            unsafe {
                mmio::copy_qwords_to_ucab(dst_base, qwords);
                let phys = mmio::to_dma_phys_addr(dst_base);
                send_gif_normal_phys_async(phys, qwords.len());
            }
        });
    }

    /// Synchronously transfers quadwords from EE RAM (`src`) into 16 KB Scratchpad RAM (`spr_offset`).
    /// Returns the number of quadwords actually transferred (`0` if `spr_offset` is out-of-range or unaligned).
    pub fn send_to_spr(spr_offset: u32, src: &[Qword]) -> usize {
        if src.is_empty() || (spr_offset as usize) >= mmio::SCRATCHPAD_SIZE || (spr_offset & 0xF) != 0 {
            return 0;
        }
        let max_qwc = (mmio::SCRATCHPAD_SIZE - spr_offset as usize) / 16;
        let qwc = src.len().min(max_qwc);
        if qwc == 0 {
            return 0;
        }
        wait_channel(D9_TO_SPR_BASE);
        flush_cache(CacheOp::WritebackDcache);
        let addr = mmio::to_dma_phys_addr(src.as_ptr() as usize);
        unsafe {
            mmio::write_u32(D9_TO_SPR_BASE + SADR_OFFSET, spr_offset);
            mmio::write_u32(D9_TO_SPR_BASE + MADR_OFFSET, addr);
            mmio::write_u32(D9_TO_SPR_BASE + QWC_OFFSET, qwc as u32);
            mmio::write_u32(D9_TO_SPR_BASE + CHCR_OFFSET, CHCR_SEND_NORMAL);
        }
        wait_channel(D9_TO_SPR_BASE);
        qwc
    }

    /// Transfers quadwords from Scratchpad RAM (`spr_offset`) back into EE RAM (`dst`).
    /// Bounces through a 64-byte-aligned staging buffer if `dst` is not 64B-aligned/padded so
    /// post-DMA D-Cache writeback can never clobber adjacent stack/heap variables.
    /// Returns the number of quadwords actually transferred.
    pub fn recv_from_spr(spr_offset: u32, dst: &mut [Qword]) -> usize {
        #[repr(C, align(64))]
        struct AlignedSprBounce([Qword; 256]);
        static SPR_BOUNCE: CriticalCell<AlignedSprBounce> =
            CriticalCell::new(AlignedSprBounce([Qword::ZERO; 256]));

        if dst.is_empty() || (spr_offset as usize) >= mmio::SCRATCHPAD_SIZE || (spr_offset & 0xF) != 0 {
            return 0;
        }
        let max_qwc = (mmio::SCRATCHPAD_SIZE - spr_offset as usize) / 16;
        let total = dst.len().min(max_qwc);
        if total == 0 {
            return 0;
        }
        let dst_addr = dst.as_mut_ptr() as usize;
        if (dst_addr & 0x3F) == 0 && (total & 3) == 0 {
            wait_channel(D8_FROM_SPR_BASE);
            flush_cache(CacheOp::WritebackDcache);
            let addr = mmio::to_dma_phys_addr(dst_addr);
            unsafe {
                mmio::write_u32(D8_FROM_SPR_BASE + SADR_OFFSET, spr_offset);
                mmio::write_u32(D8_FROM_SPR_BASE + MADR_OFFSET, addr);
                mmio::write_u32(D8_FROM_SPR_BASE + QWC_OFFSET, total as u32);
                mmio::write_u32(D8_FROM_SPR_BASE + CHCR_OFFSET, CHCR_STR_BIT);
            }
            wait_channel(D8_FROM_SPR_BASE);
            flush_cache(CacheOp::WritebackDcache);
        } else {
            SPR_BOUNCE.with(|bounce| {
                let bounce_ptr = bounce.0.as_mut_ptr();
                let bounce_phys = mmio::to_dma_phys_addr(bounce_ptr as usize);
                let uc = mmio::to_uncached_addr(bounce_ptr as usize) as *const Qword;
                let mut off = 0usize;
                // Flush once before the loop so no cached line for `SPR_BOUNCE` can write back later;
                // all reads below use its uncached KUSEG mirror `uc`.
                flush_cache(CacheOp::WritebackDcache);
                while off < total {
                    let take = (total - off).min(256);
                    wait_channel(D8_FROM_SPR_BASE);
                    unsafe {
                        mmio::write_u32(
                            D8_FROM_SPR_BASE + SADR_OFFSET,
                            spr_offset.wrapping_add((off * 16) as u32),
                        );
                        mmio::write_u32(D8_FROM_SPR_BASE + MADR_OFFSET, bounce_phys);
                        mmio::write_u32(D8_FROM_SPR_BASE + QWC_OFFSET, take as u32);
                        mmio::write_u32(D8_FROM_SPR_BASE + CHCR_OFFSET, CHCR_STR_BIT);
                    }
                    wait_channel(D8_FROM_SPR_BASE);
                    for i in 0..take {
                        dst[off + i] = unsafe { core::ptr::read_volatile(uc.add(i)) };
                    }
                    off += take;
                }
            });
        }
        total
    }

    /// Synchronously streams MPEG quadwords from EE RAM into the IPU input FIFO via DMA Channel 4 (`toIPU`).
    pub fn send_to_ipu(qwords: &[Qword]) {
        if qwords.is_empty() {
            return;
        }
        flush_cache(CacheOp::WritebackDcache);
        let mut offset = 0usize;
        while offset < qwords.len() {
            let chunk = (qwords.len() - offset).min(u16::MAX as usize);
            wait_channel(D4_TO_IPU_BASE);
            let addr = mmio::to_dma_phys_addr(qwords[offset..].as_ptr() as usize);
            unsafe {
                mmio::write_u32(D4_TO_IPU_BASE + MADR_OFFSET, addr);
                mmio::write_u32(D4_TO_IPU_BASE + QWC_OFFSET, chunk as u32);
                mmio::write_u32(D4_TO_IPU_BASE + CHCR_OFFSET, CHCR_SEND_NORMAL);
            }
            offset += chunk;
        }
        wait_channel(D4_TO_IPU_BASE);
    }

    /// Arms an asynchronous `D4_TO_IPU` transfer (`<= 65535` QWs) without blocking on completion.
    /// Required for concurrent `toIPU` + `fromIPU` + `IPU_CMD` operations such as `IPU CSC`.
    ///
    /// # Safety
    /// Caller must flush D-Cache before calling and keep the backing memory alive and unmodified
    /// until `wait_channel(D4_TO_IPU_BASE)` returns.
    pub unsafe fn start_send_to_ipu_phys(phys_addr: u32, qwc: u16) {
        if qwc == 0 {
            return;
        }
        wait_channel(D4_TO_IPU_BASE);
        unsafe {
            mmio::write_u32(D4_TO_IPU_BASE + MADR_OFFSET, phys_addr);
            mmio::write_u32(D4_TO_IPU_BASE + QWC_OFFSET, u32::from(qwc));
            mmio::write_u32(D4_TO_IPU_BASE + CHCR_OFFSET, CHCR_SEND_NORMAL);
        }
    }

    /// Arms an asynchronous `D3_FROM_IPU` transfer (`<= 65535` QWs) without blocking on completion.
    ///
    /// # Safety
    /// `phys_addr` must be 64-byte cache-line aligned (or accessed strictly uncached) and remain
    /// valid and exclusively owned until `wait_channel(D3_FROM_IPU_BASE)` returns.
    pub unsafe fn start_recv_from_ipu_phys(phys_addr: u32, qwc: u16) {
        if qwc == 0 {
            return;
        }
        wait_channel(D3_FROM_IPU_BASE);
        unsafe {
            mmio::write_u32(D3_FROM_IPU_BASE + MADR_OFFSET, phys_addr);
            mmio::write_u32(D3_FROM_IPU_BASE + QWC_OFFSET, u32::from(qwc));
            mmio::write_u32(D3_FROM_IPU_BASE + CHCR_OFFSET, CHCR_STR_BIT);
        }
    }

    /// Synchronously reads converted RGBA/block quadwords already produced by the IPU output FIFO
    /// via DMA Channel 3 (`fromIPU`), bouncing through a 64B-aligned staging buffer if `dst` is
    /// not 64B-aligned/padded so post-DMA D-Cache invalidation cannot clobber adjacent memory.
    pub fn recv_from_ipu(dst: &mut [Qword]) {
        #[repr(C, align(64))]
        struct AlignedIpuBounce([Qword; 256]);
        static IPU_RECV_BOUNCE: CriticalCell<AlignedIpuBounce> =
            CriticalCell::new(AlignedIpuBounce([Qword::ZERO; 256]));

        if dst.is_empty() {
            return;
        }
        let dst_addr = dst.as_mut_ptr() as usize;
        if (dst_addr & 0x3F) == 0 && (dst.len() & 3) == 0 {
            flush_cache(CacheOp::WritebackDcache);
            let mut offset = 0usize;
            while offset < dst.len() {
                let chunk = (dst.len() - offset).min(u16::MAX as usize);
                let addr = mmio::to_dma_phys_addr(dst[offset..].as_mut_ptr() as usize);
                unsafe { start_recv_from_ipu_phys(addr, chunk as u16) };
                offset += chunk;
            }
            wait_channel(D3_FROM_IPU_BASE);
            flush_cache(CacheOp::WritebackDcache);
        } else {
            IPU_RECV_BOUNCE.with(|bounce| {
                let bounce_ptr = bounce.0.as_mut_ptr();
                let bounce_phys = mmio::to_dma_phys_addr(bounce_ptr as usize);
                let uc = mmio::to_uncached_addr(bounce_ptr as usize) as *const Qword;
                flush_cache(CacheOp::WritebackDcache);
                let mut off = 0usize;
                while off < dst.len() {
                    let take = (dst.len() - off).min(256);
                    unsafe { start_recv_from_ipu_phys(bounce_phys, take as u16) };
                    wait_channel(D3_FROM_IPU_BASE);
                    for i in 0..take {
                        dst[off + i] = unsafe { core::ptr::read_volatile(uc.add(i)) };
                    }
                    off += take;
                }
            });
        }
    }
}

/// Scratchpad address offset (`D8_SADR` / `D9_SADR`) within DMAC SPR channels.
pub const SADR_OFFSET: usize = 0x80;
