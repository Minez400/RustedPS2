//! PlayStation 2 Subsystem Interface (SIF / SBUS) registers & EE<->IOP RPC contracts.
//! Addresses, structs, and server IDs verified against `ps2sdk/common/include/sifcmd-common.h` and `sifdma.h`.

/// EE SBUS / SIF register map (`0x1000_F200..=0x1000_F260`).
pub const SIF_REG_MSCOM: usize = 0x1000_F200;
pub const SIF_REG_SMCOM: usize = 0x1000_F210;
pub const SIF_REG_MSFLAG: usize = 0x1000_F220;
pub const SIF_REG_SMFLAG: usize = 0x1000_F230;
pub const SIF_REG_CTRL: usize = 0x1000_F240;

/// EE DMAC channels dedicated to SIF transfers.
pub const D5_SIF0_IOP_TO_EE_BASE: usize = 0x1000_C000;
pub const D6_SIF1_EE_TO_IOP_BASE: usize = 0x1000_C400;

/// DMAC `D_STAT` bit for channel 5 (`SIF0`).
pub const DMAC_STAT_SIF0: u32 = 1 << 5;

/// `SMFLAG` status bits indicating IOP SIF initialization state.
pub const SIF_STAT_SIFINIT: u32 = 0x0001_0000;
pub const SIF_STAT_CMDINIT: u32 = 0x0002_0000;
pub const SIF_STAT_BOOTEND: u32 = 0x0004_0000;

/// SIF DMA transfer attributes (`sifdma.h`).
pub const SIF_DMA_INT_I: i32 = 0x02;
pub const SIF_DMA_INT_O: i32 = 0x04;
pub const SIF_DMA_ERT: i32 = 0x40;

/// SIF system command IDs (`sifcmd-common.h`).
pub const SIF_CMD_ID_SYSTEM: u32 = 0x8000_0000;
pub const SIF_CMD_CHANGE_SADDR: u32 = SIF_CMD_ID_SYSTEM;
pub const SIF_CMD_SET_SREG: u32 = SIF_CMD_ID_SYSTEM | 1;
pub const SIF_CMD_INIT_CMD: u32 = SIF_CMD_ID_SYSTEM | 2;
pub const SIF_CMD_RESET_CMD: u32 = SIF_CMD_ID_SYSTEM | 3;
pub const SIF_CMD_RPC_END: u32 = SIF_CMD_ID_SYSTEM | 8;
pub const SIF_CMD_RPC_BIND: u32 = SIF_CMD_ID_SYSTEM | 9;
pub const SIF_CMD_RPC_CALL: u32 = SIF_CMD_ID_SYSTEM | 10;
pub const SIF_CMD_RPC_RDATA: u32 = SIF_CMD_ID_SYSTEM | 12;

/// Standard PS2 IOP SIFRPC server IDs (verified against `ps2sdk`).
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SifServerId {
    FileIo = 0x8000_0001,
    LoadFile = 0x8000_0006,
    PadManNew = 0x8000_0100,
    PadManNewPort2 = 0x8000_0101,
    PadManOld = 0x8000_010F,
    PadManOldPort2 = 0x8000_011F,
    McServ = 0x8000_0400,
    AudSrv = 0x0870_884E,
}

/// 16-byte aligned SIF command packet header (`t_SifCmdHeader` in `sifcmd-common.h`).
/// Word 0 packs `psize: u8` (bits 0..8) and `dsize: 24-bit` (bits 8..32).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifCmdHeader {
    pub psize_dsize: u32,
    pub dest_iop_addr: u32,
    pub cid: u32,
    pub opt: u32,
}

impl SifCmdHeader {
    #[inline]
    pub const fn new(psize: u32, dsize: u32, dest_iop_addr: u32, cid: u32) -> Self {
        Self {
            psize_dsize: (psize & 0xFF) | ((dsize & 0x00FF_FFFF) << 8),
            dest_iop_addr,
            cid,
            opt: 0,
        }
    }

    #[inline]
    pub const fn with_opt(mut self, opt: u32) -> Self {
        self.opt = opt;
        self
    }

    #[inline]
    pub const fn psize(self) -> u32 {
        self.psize_dsize & 0xFF
    }

    #[inline]
    pub const fn dsize(self) -> u32 {
        self.psize_dsize >> 8
    }
}

/// C-ABI descriptor (`t_SifDmaTransfer` in `sifdma.h`) passed to `sceSifSetDma` (`0x77`).
#[repr(C)]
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
        flush_cache(CacheOp::WritebackDcache);
        let mut remaining = qwc as usize;
        let mut cur_addr = src_ee_addr;
        while remaining > 0 {
            let chunk = remaining.min(u16::MAX as usize);
            dmac::hw::wait_channel(D6_SIF1_EE_TO_IOP_BASE);
            let phys = mmio::to_dma_phys_addr(cur_addr);
            unsafe {
                mmio::write_u32(D6_SIF1_EE_TO_IOP_BASE + MADR_OFFSET, phys);
                mmio::write_u32(D6_SIF1_EE_TO_IOP_BASE + QWC_OFFSET, chunk as u32);
                mmio::write_u32(D6_SIF1_EE_TO_IOP_BASE + CHCR_OFFSET, CHCR_SEND_NORMAL);
            }
            cur_addr = cur_addr.wrapping_add(chunk * 16);
            remaining -= chunk;
        }
    }
}
