//! IOP (Input/Output Processor) control, reset/UDNL reboot, IRX loading, and ROMVER access.
//!
//! ABI layouts verified against `ps2sdk/common/include/sifcmd-common.h` and `loadfile-common.h`.

use crate::sif::SifCmdHeader;

pub const RESET_ARG_MAX: usize = 79;
pub const LF_PATH_MAX: usize = 252;
pub const LF_ARG_MAX: usize = 252;
pub const LF_F_MOD_LOAD: i32 = 0;
pub const LF_F_MOD_BUF_LOAD: i32 = 6;
pub const LF_F_SEARCH_MOD_BY_NAME: i32 = 9;
pub const SID_IOP_HEAP: u32 = 0x8000_0003;
pub const MAX_TRACKED_IRX: usize = 32;

/// Default PlayStation 2 ROM0 IRX module paths loaded for controller, memory card, and audio.
pub const DEFAULT_CORE_IRX_PATHS: [&str; 4] = [
    "rom0:SIO2MAN",
    "rom0:PADMAN",
    "rom0:MCMAN",
    "rom0:MCSERV",
];

/// C-ABI `SifCmdResetData_t` packet (`sifcmd-common.h`), 128 bytes aligned to 64 bytes.
#[repr(C, align(64))]
#[derive(Clone, Copy, Debug)]
pub struct SifCmdResetData {
    pub header: SifCmdHeader,
    pub arglen: i32,
    pub mode: i32,
    pub arg: [u8; RESET_ARG_MAX + 1],
}

impl SifCmdResetData {
    pub const fn zeroed() -> Self {
        Self {
            header: SifCmdHeader::new(128, 0, 0, 0x8000_0003),
            arglen: 0,
            mode: 0,
            arg: [0; RESET_ARG_MAX + 1],
        }
    }

    pub fn set_arg(&mut self, arg_str: &str) {
        let bytes = arg_str.as_bytes();
        let n = bytes.len().min(RESET_ARG_MAX);
        self.arg.fill(0);
        self.arg[..n].copy_from_slice(&bytes[..n]);
        self.arglen = n as i32;
    }
}

/// C-ABI `struct _lf_module_buffer_load_arg` (`loadfile-common.h`), 512 bytes aligned to 16.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug)]
pub struct LfModuleBufferLoadArg {
    pub iop_ptr_or_result: u32,
    pub arglen_or_modres: i32,
    pub unused: [u8; LF_PATH_MAX],
    pub args: [u8; LF_ARG_MAX],
}

impl LfModuleBufferLoadArg {
    pub const fn zeroed() -> Self {
        Self {
            iop_ptr_or_result: 0,
            arglen_or_modres: 0,
            unused: [0; LF_PATH_MAX],
            args: [0; LF_ARG_MAX],
        }
    }
}

/// Formats `rom0:UDNL <img_path>` into `out` (`RESET_ARG_MAX` max payload).
pub fn format_udnl_reboot_args(img_path: &str, out: &mut [u8]) -> Option<usize> {
    const PREFIX: &[u8] = b"rom0:UDNL ";
    let src = img_path.as_bytes();
    let total = PREFIX.len() + src.len();
    if total > RESET_ARG_MAX || total > out.len() {
        return None;
    }
    out[..PREFIX.len()].copy_from_slice(PREFIX);
    out[PREFIX.len()..total].copy_from_slice(src);
    Some(total)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IopModuleRecord {
    pub name: [u8; 32],
    pub name_len: u8,
    pub module_id: i32,
}

impl IopModuleRecord {
    pub const fn empty() -> Self {
        Self {
            name: [0; 32],
            name_len: 0,
            module_id: -1,
        }
    }

    pub fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len as usize]).unwrap_or("")
    }
}

/// Deterministic IOP module/reboot state tracker shared between host tests and PS2 runtime.
pub struct IopManager {
    reboot_count: u32,
    modules: [IopModuleRecord; MAX_TRACKED_IRX],
    count: usize,
}

impl IopManager {
    pub const fn new() -> Self {
        Self {
            reboot_count: 0,
            modules: [IopModuleRecord::empty(); MAX_TRACKED_IRX],
            count: 0,
        }
    }

    #[inline]
    pub const fn reboot_count(&self) -> u32 {
        self.reboot_count
    }

    #[inline]
    pub const fn loaded_count(&self) -> usize {
        self.count
    }

    pub fn record_module_loaded(&mut self, name: &str, module_id: i32) {
        if let Some(existing) = self
            .modules[..self.count]
            .iter_mut()
            .find(|m| m.name_str() == name)
        {
            existing.module_id = module_id;
            return;
        }
        if self.count >= MAX_TRACKED_IRX {
            return;
        }
        let mut rec = IopModuleRecord::empty();
        let bytes = name.as_bytes();
        let n = bytes.len().min(rec.name.len());
        rec.name[..n].copy_from_slice(&bytes[..n]);
        rec.name_len = n as u8;
        rec.module_id = module_id;
        self.modules[self.count] = rec;
        self.count += 1;
    }

    pub fn is_module_loaded(&self, name: &str) -> bool {
        self.modules[..self.count]
            .iter()
            .any(|m| m.name_str() == name)
    }

    pub fn mark_rebooted(&mut self) {
        self.reboot_count = self.reboot_count.wrapping_add(1);
        self.count = 0;
    }
}

impl Default for IopManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use core::ptr::{read_volatile, write_volatile};

    use ps2_hal::mmio::to_dma_phys_addr;
    use ps2_hal::syscall::{ee_sync, flush_cache, spin_nops, CacheOp};
    use ps2_hal::system::RomVersion;

    use crate::sif::{SifDmaTransfer, SifServerId};
    use crate::sif_rpc::hw::{
        sif_get_other_data, sif_init_rpc, sif_iop_reset, sif_iop_sync, sif_load_module,
        AlignedDmaBuf, SifRpcClient,
    };
    use crate::sif_rpc::SifError;

    use super::*;

    #[repr(C)]
    struct LoadHeapArg {
        addr_or_res: u32,
        path: [u8; 252],
    }

    static IOP_HEAP_CLIENT: SifRpcClient = SifRpcClient::new();
    static LOADFILE_CLIENT: SifRpcClient = SifRpcClient::new();
    static HEAP_RPC_BUF: AlignedDmaBuf<[u32; 16]> = AlignedDmaBuf::new([0; 16]);
    static HEAP_LOAD_ARG: AlignedDmaBuf<LoadHeapArg> = AlignedDmaBuf::new(LoadHeapArg {
        addr_or_res: 0,
        path: [0; 252],
    });
    static LF_BUF_ARG: AlignedDmaBuf<LfModuleBufferLoadArg> =
        AlignedDmaBuf::new(LfModuleBufferLoadArg::zeroed());
    static IOP_UPLOAD_BOUNCE: AlignedDmaBuf<[u8; 4096]> = AlignedDmaBuf::new([0; 4096]);

    fn ensure_iop_heap() -> Result<(), SifError> {
        if IOP_HEAP_CLIENT.ensure_bound(SID_IOP_HEAP, 16_384)? {
            Ok(())
        } else {
            Err(SifError::IopNotReady)
        }
    }

    fn ensure_loadfile() -> Result<(), SifError> {
        if LOADFILE_CLIENT.ensure_bound(SifServerId::LoadFile as u32, 16_384)? {
            Ok(())
        } else {
            Err(SifError::IopNotReady)
        }
    }

    /// Uploads arbitrary EE memory into an allocated IOP RAM address via SIF DMA, transparently
    /// bouncing unaligned/unpadded slices through a shared 64-byte-aligned static staging buffer.
    pub fn dma_upload_to_iop(src: &[u8], dst_iop_addr: u32) -> Result<(), SifError> {
        if src.is_empty() {
            return Ok(());
        }
        let aligned_len = (src.len() + 15) & !15;
        let is_aligned = ((src.as_ptr() as usize) & 0xF) == 0 && (src.len() & 0xF) == 0;
        if is_aligned {
            flush_cache(CacheOp::WritebackDcache);
            ee_sync();
            let dmat = SifDmaTransfer {
                src_ee_phys: to_dma_phys_addr(src.as_ptr() as usize),
                dst_iop_addr,
                size_bytes: aligned_len as u32,
                attr: 0,
            };
            let qid = unsafe { ps2_hal::syscall::sif_set_dma((&raw const dmat).cast(), 1) };
            if qid == 0 {
                return Err(SifError::DmaFailed);
            }
            while ps2_hal::syscall::sif_dma_stat(qid) >= 0 {
                spin_nops();
            }
            return Ok(());
        }

        IOP_UPLOAD_BOUNCE.with_uncached(|bounce_uc, bounce_phys| {
            let bounce_ptr = bounce_uc.cast::<u8>();
            let mut off = 0usize;
            while off < src.len() {
                let take = (src.len() - off).min(4096);
                let chunk_aligned = (take + 15) & !15;
                unsafe {
                    core::ptr::copy_nonoverlapping(src.as_ptr().add(off), bounce_ptr, take);
                    if chunk_aligned > take {
                        core::ptr::write_bytes(bounce_ptr.add(take), 0, chunk_aligned - take);
                    }
                }
                ee_sync();
                let dmat = SifDmaTransfer {
                    src_ee_phys: bounce_phys,
                    dst_iop_addr: dst_iop_addr.wrapping_add(off as u32),
                    size_bytes: chunk_aligned as u32,
                    attr: 0,
                };
                let qid = unsafe { ps2_hal::syscall::sif_set_dma((&raw const dmat).cast(), 1) };
                if qid == 0 {
                    return Err(SifError::DmaFailed);
                }
                while ps2_hal::syscall::sif_dma_stat(qid) >= 0 {
                    spin_nops();
                }
                off += take;
            }
            Ok(())
        })
    }

    /// Resets the IOP with optional UDNL / reboot argument and blocks (with timeout) until `SIF_STAT_BOOTEND`.
    pub fn reset_and_sync(arg: &str, mode: i32) -> Result<(), SifError> {
        const IOP_SYNC_TIMEOUT_SPINS: u32 = 4_000_000;
        sif_init_rpc()?;
        sif_iop_reset(arg, mode)?;
        let mut spins = 0u32;
        while !sif_iop_sync() {
            spins += 1;
            if spins >= IOP_SYNC_TIMEOUT_SPINS {
                return Err(SifError::RpcInitTimeout);
            }
            spin_nops();
        }
        sif_init_rpc()
    }

    /// Reboots IOP using an `IOPRP` replacement image (`rom0:UDNL <img_path>`).
    pub fn reboot_udnl(img_path: &str) -> Result<(), SifError> {
        let mut buf = [0u8; 80];
        let n = format_udnl_reboot_args(img_path, &mut buf).ok_or(SifError::IopNotReady)?;
        let arg = core::str::from_utf8(&buf[..n]).unwrap_or("");
        reset_and_sync(arg, 0)
    }

    pub fn alloc_iop_heap(size_bytes: usize) -> Result<u32, SifError> {
        ensure_iop_heap()?;
        HEAP_RPC_BUF.with_uncached(|buf_uc, phys| {
            let word = buf_uc.cast::<u32>();
            unsafe { write_volatile(word, size_bytes as u32) };
            IOP_HEAP_CLIENT.call_bound_uncached(1, phys, 4, phys, 4)?;
            Ok(unsafe { read_volatile(word) })
        })
    }

    pub fn free_iop_heap(iop_addr: u32) -> Result<i32, SifError> {
        ensure_iop_heap()?;
        HEAP_RPC_BUF.with_uncached(|buf_uc, phys| {
            let word = buf_uc.cast::<u32>();
            unsafe { write_volatile(word, iop_addr) };
            IOP_HEAP_CLIENT.call_bound_uncached(2, phys, 4, phys, 4)?;
            Ok(unsafe { read_volatile(word) as i32 })
        })
    }

    pub fn load_iop_heap_file(path: &str, iop_addr: u32) -> Result<i32, SifError> {
        ensure_iop_heap()?;
        let bytes = path.as_bytes();
        let n = bytes.len().min(251);
        HEAP_LOAD_ARG.with_uncached(|arg_uc, phys| {
            unsafe {
                write_volatile(&mut (*arg_uc).addr_or_res, iop_addr);
                for i in 0..252 {
                    write_volatile(&mut (*arg_uc).path[i], if i < n { bytes[i] } else { 0 });
                }
            }
            IOP_HEAP_CLIENT.call_bound_uncached(
                3,
                phys,
                core::mem::size_of::<LoadHeapArg>(),
                phys,
                4,
            )?;
            Ok(unsafe { read_volatile(&(*arg_uc).addr_or_res) as i32 })
        })
    }

    /// Reads 14-byte BIOS version from IOP (`rom:ROMVER`) using IOP Heap + `SIF_CMD_RPC_RDATA`.
    pub fn read_romver() -> Result<RomVersion, SifError> {
        let iop_addr = alloc_iop_heap(256)?;
        if iop_addr == 0 {
            return Err(SifError::IopNotReady);
        }
        let res = load_iop_heap_file("rom:ROMVER", iop_addr);
        if res.unwrap_or(-1) < 0 {
            let _ = free_iop_heap(iop_addr);
            return Err(SifError::IopNotReady);
        }

        let mut temp = [0u8; 64];
        let rd = sif_get_other_data(iop_addr, &mut temp);
        let _ = free_iop_heap(iop_addr);
        rd?;
        RomVersion::parse(&temp[..14]).ok_or(SifError::IopNotReady)
    }

    pub fn load_module_path(path: &str, args: &str) -> Result<i32, SifError> {
        let out = sif_load_module(path, args)?;
        Ok(out.module_id)
    }

    /// Transfers an IRX buffer in EE RAM into IOP heap and triggers `LF_F_MOD_BUF_LOAD`.
    /// Safely bounces unaligned/unpadded slices through a 64-byte aligned staging buffer.
    pub fn load_module_buffer(irx_bytes: &[u8], args: &str) -> Result<i32, SifError> {
        if irx_bytes.is_empty() {
            return Err(SifError::ModuleLoadFailed(-1));
        }
        // Enable `LF_F_MOD_BUF_LOAD (6)` on stock PS2 BIOS `rom0:LOADFILE` once per IOP boot.
        let _ = crate::sbv::hw::patch_enable_lmb();
        ensure_loadfile()?;
        let aligned_len = (irx_bytes.len() + 15) & !15;
        let iop_addr = alloc_iop_heap(aligned_len)?;
        if iop_addr == 0 {
            return Err(SifError::IopNotReady);
        }

        if let Err(err) = dma_upload_to_iop(irx_bytes, iop_addr) {
            let _ = free_iop_heap(iop_addr);
            return Err(err);
        }

        let arg_bytes = args.as_bytes();
        let n = arg_bytes.len().min(LF_ARG_MAX);
        let call_res = LF_BUF_ARG.with_uncached(|arg_uc, phys| {
            unsafe {
                write_volatile(&mut (*arg_uc).iop_ptr_or_result, iop_addr);
                write_volatile(&mut (*arg_uc).arglen_or_modres, n as i32);
                for i in 0..LF_ARG_MAX {
                    write_volatile(&mut (*arg_uc).args[i], if i < n { arg_bytes[i] } else { 0 });
                }
            }
            LOADFILE_CLIENT.call_bound_uncached(
                LF_F_MOD_BUF_LOAD,
                phys,
                core::mem::size_of::<LfModuleBufferLoadArg>(),
                phys,
                8,
            )?;
            Ok(unsafe { read_volatile(&(*arg_uc).iop_ptr_or_result) as i32 })
        });
        let _ = free_iop_heap(iop_addr);
        let res = call_res?;
        if res < 0 {
            Err(SifError::ModuleLoadFailed(res))
        } else {
            Ok(res)
        }
    }
}
