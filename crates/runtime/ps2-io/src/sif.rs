//! PlayStation 2 Subsystem Interface (SIF / SBUS) registers & EE<->IOP RPC contracts.
//! Addresses and Server IDs verified against `ps2sdk/ee/kernel/include/sifcmd.h`, `ee_regs.h`, and `ps2tek`.

/// EE SBUS / SIF register map (`0x1000_F200..=0x1000_F260`).
pub const SIF_REG_MSCOM: usize = 0x1000_F200;
pub const SIF_REG_SMCOM: usize = 0x1000_F210;
pub const SIF_REG_MSFLAG: usize = 0x1000_F220;
pub const SIF_REG_SMFLAG: usize = 0x1000_F230;
pub const SIF_REG_CTRL: usize = 0x1000_F240;

/// EE DMAC channels dedicated to SIF transfers.
pub const D5_SIF0_IOP_TO_EE_BASE: usize = 0x1000_C000;
pub const D6_SIF1_EE_TO_IOP_BASE: usize = 0x1000_C400;

/// `SMFLAG` bit indicating IOP SIF RPC daemon is initialized and ready.
pub const SIF_STAT_SIFINIT: u32 = 0x0001_0000;
/// `SMFLAG` bit indicating EE<->IOP boot handshake completed.
pub const SIF_STAT_BOOTEND: u32 = 0x0004_0000;

/// Standard PS2 IOP SIFRPC server IDs (verified against `ps2sdk`).
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SifServerId {
    FileIo = 0x8000_0001,
    LoadFile = 0x8000_0006,
    PadManNew = 0x8000_0100,
    PadManOld = 0x8000_010F,
    McServ = 0x8000_0400,
    AudSrv = 0x8708_84D0,
}

/// 16-byte aligned SIF command packet header sent over SIF1 DMA.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifCmdHeader {
    pub psize: u32,
    pub dsize: u32,
    pub dest_iop_addr: u32,
    pub cid: u32,
}

impl SifCmdHeader {
    pub const fn new(psize: u32, dsize: u32, dest_iop_addr: u32, cid: u32) -> Self {
        Self {
            psize,
            dsize,
            dest_iop_addr,
            cid,
        }
    }
}

/// Descriptor for a DMA transfer between EE RAM and IOP RAM across SIF1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SifDmaTransfer {
    pub src_ee_phys: u32,
    pub dst_iop_addr: u32,
    pub size_bytes: u32,
    pub attr: u32,
}

impl SifDmaTransfer {
    /// Rounds transfer size up to 16-byte SIF DMA alignment.
    #[inline]
    pub const fn aligned_qwc(self) -> u32 {
        self.size_bytes.div_ceil(16)
    }
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use ps2_hal::dmac::{self, CHCR_OFFSET, CHCR_SEND_NORMAL, MADR_OFFSET, QWC_OFFSET};
    use ps2_hal::mmio;
    use ps2_hal::syscall::{flush_cache, CacheOp};

    use super::*;

    /// Returns `true` if the IOP reports SIF initialization via `SMFLAG`.
    #[inline]
    pub fn is_iop_sif_ready() -> bool {
        let flags = unsafe { mmio::read_u32(SIF_REG_SMFLAG) };
        (flags & SIF_STAT_SIFINIT) != 0
    }

    /// Reads the IOP->EE `SMCOM` mailbox word.
    #[inline]
    pub fn read_smcom() -> u32 {
        unsafe { mmio::read_u32(SIF_REG_SMCOM) }
    }

    /// Writes the EE->IOP `MSCOM` mailbox word.
    #[inline]
    pub fn write_mscom(value: u32) {
        unsafe { mmio::write_u32(SIF_REG_MSCOM, value) }
    }

    /// Dispatches a 16-byte aligned EE->IOP buffer over DMAC Channel 6 (`SIF1`).
    pub fn send_sif1_normal(src_ee_addr: usize, qwc: u32) {
        if qwc == 0 {
            return;
        }
        dmac::hw::wait_channel(D6_SIF1_EE_TO_IOP_BASE);
        flush_cache(CacheOp::WritebackDcache);
        let phys = mmio::to_dma_phys_addr(src_ee_addr);
        unsafe {
            mmio::write_u32(D6_SIF1_EE_TO_IOP_BASE + MADR_OFFSET, phys);
            mmio::write_u32(D6_SIF1_EE_TO_IOP_BASE + QWC_OFFSET, qwc);
            mmio::write_u32(D6_SIF1_EE_TO_IOP_BASE + CHCR_OFFSET, CHCR_SEND_NORMAL);
        }
    }
}
