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

pub const D1_VIF1_BASE: usize = 0x1000_9000;
pub const D2_GIF_BASE: usize = 0x1000_A000;
pub const D8_FROM_SPR_BASE: usize = 0x1000_D000;
pub const D9_TO_SPR_BASE: usize = 0x1000_D400;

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

#[cfg(target_arch = "mips")]
pub mod hw {
    use ps2_formats::Qword;

    use super::*;
    use crate::mmio;
    use crate::syscall::{flush_cache, CacheOp};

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
        unsafe {
            while (mmio::read_u32(channel_base + CHCR_OFFSET) & CHCR_STR_BIT) != 0 {
                core::arch::asm!(
                    "nop", "nop", "nop", "nop", "nop", "nop",
                    options(nomem, nostack)
                );
            }
        }
    }

    /// Sends a 16-byte aligned slice of quadwords via DMA Path 3 (`D2` -> GIF) in Normal mode.
    /// Automatically writes back D-Cache before starting DMA.
    pub fn send_gif_normal(qwords: &[Qword]) {
        if qwords.is_empty() {
            return;
        }
        wait_channel(D2_GIF_BASE);
        flush_cache(CacheOp::WritebackDcache);
        let addr = mmio::to_dma_phys_addr(qwords.as_ptr() as usize);
        unsafe {
            mmio::write_u32(D2_GIF_BASE + MADR_OFFSET, addr);
            mmio::write_u32(D2_GIF_BASE + QWC_OFFSET, qwords.len() as u32);
            mmio::write_u32(D2_GIF_BASE + CHCR_OFFSET, CHCR_SEND_NORMAL);
        }
    }
}
