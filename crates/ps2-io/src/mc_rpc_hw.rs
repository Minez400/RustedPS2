//! Hardware MIPS EE-side SIFRPC calls for `MCMAN`/`MCSERV` (`0x8000_0400`).

#![cfg(target_arch = "mips")]

use core::ptr::{read_volatile, write_volatile};

use ps2_hal::critical::CriticalCell;
use ps2_hal::mmio::{to_dma_phys_addr, to_uncached_addr};
use ps2_hal::syscall::spin_nops;

use crate::fileio::SeekFrom;
use crate::mc_rpc::{
    copy_mc_path, mc_attr, mc_rpc_opcode, sanitize_mc_open_flags, McCardInfo, McDescParam,
    McDirEntry, McEndParamNew, McEndParamOld, McNameParam, McRpcError, McRpcOp, McRpcStat,
    McServerKind, McType, MCSERV_RPC_ID, MC_MAX_PATH,
};
use crate::sif_rpc::hw::{
    iop_reboot_count, sif_init_rpc, sif_load_module, AlignedDmaBuf, SifRpcClient,
};
use crate::sif_rpc::SifError;

const MC_IO_CHUNK: usize = 16_384;

static MC_CLIENT: SifRpcClient = SifRpcClient::new();
static MC_INIT_STATE: CriticalCell<(u32, McServerKind)> =
    CriticalCell::new((u32::MAX, McServerKind::OldMc));
static MC_MODS_EPOCH: CriticalCell<u32> = CriticalCell::new(u32::MAX);
static MC_SEND: AlignedDmaBuf<[u8; 1088]> = AlignedDmaBuf::new([0; 1088]);
static MC_RECV: AlignedDmaBuf<[u8; 64]> = AlignedDmaBuf::new([0; 64]);
static MC_END: AlignedDmaBuf<[u8; MC_MAX_PATH]> = AlignedDmaBuf::new([0; MC_MAX_PATH]);
static MC_DIR_DMA: AlignedDmaBuf<[McDirEntry; 64]> = AlignedDmaBuf::new(
    [McDirEntry {
        created: crate::mc_rpc::McDateTime {
            resv2: 0,
            sec: 0,
            min: 0,
            hour: 0,
            day: 0,
            month: 0,
            year: 0,
        },
        modified: crate::mc_rpc::McDateTime {
            resv2: 0,
            sec: 0,
            min: 0,
            hour: 0,
            day: 0,
            month: 0,
            year: 0,
        },
        file_size_bytes: 0,
        attr_file: 0,
        reserve1: 0,
        reserve2: 0,
        pda_apl_no: 0,
        entry_name: [0; 32],
    }; 64],
);
static MC_IO_DMA: AlignedDmaBuf<[u8; MC_IO_CHUNK]> = AlignedDmaBuf::new([0; MC_IO_CHUNK]);

fn map_sif(err: SifError) -> McRpcError {
    match err {
        SifError::IopNotReady => McRpcError::IoFailure(-101),
        SifError::RpcInitTimeout => McRpcError::IoFailure(-102),
        SifError::DmacHandlerFailed => McRpcError::IoFailure(-103),
        SifError::PacketExhausted => McRpcError::IoFailure(-104),
        SifError::SemaphoreFailed => McRpcError::IoFailure(-105),
        SifError::DmaFailed => McRpcError::IoFailure(-106),
        SifError::BindTimeout => McRpcError::IoFailure(-107),
        SifError::NotBound => McRpcError::IoFailure(-108),
        SifError::ModuleLoadFailed(code) => McRpcError::IoFailure(code),
    }
}

fn check_mc_status(res: i32) -> Result<i32, McRpcError> {
    if res < 0 {
        Err(McRpcError::from_mc_code(res))
    } else {
        Ok(res)
    }
}

fn copy_unaligned_head_tail(
    v1: i32,
    v2: i32,
    d1: u32,
    d2: u32,
    s1: &[u8],
    s2: &[u8],
    dma_phys_start: usize,
    dma_len: usize,
) {
    let dma_end = dma_phys_start.saturating_add(dma_len);
    if v1 > 0 && d1 != 0 {
        let d = to_dma_phys_addr(d1 as usize) as usize;
        let n = (v1 as usize).min(s1.len());
        if d >= dma_phys_start && d.saturating_add(n) <= dma_end {
            let dst = to_uncached_addr(d) as *mut u8;
            unsafe { core::ptr::copy_nonoverlapping(s1.as_ptr(), dst, n) };
        }
    }
    if v2 > 0 && d2 != 0 {
        let d = to_dma_phys_addr(d2 as usize) as usize;
        let n = (v2 as usize).min(s2.len());
        if d >= dma_phys_start && d.saturating_add(n) <= dma_end {
            let dst = to_uncached_addr(d) as *mut u8;
            unsafe { core::ptr::copy_nonoverlapping(s2.as_ptr(), dst, n) };
        }
    }
}

#[inline]
fn is_resident_modres(modres: i32) -> bool {
    modres == 0 || modres == 2
}

/// ~1 ms EE delay matching PS2SDK `libmc.c` `nopdelay()` so low-priority IOP `XMCSERV`
/// (`prio 0x68`) is never starved by back-to-back `SIF_CMD_RPC_BIND` interrupts.
#[inline]
fn mc_bind_backoff() {
    for _ in 0..8_192 {
        spin_nops();
    }
}

fn load_mc_irx_modules(epoch: u32) -> Result<(), McRpcError> {
    if MC_MODS_EPOCH.get() == epoch {
        return Ok(());
    }

    // Match `PadDriver` SIO2 generation: try `XMCMAN`+`XMCSERV` first and verify resident status
    // (`0 = MODULE_RESIDENT_END`, `2 = MODULE_REMOVABLE_END`). Never load legacy `MCMAN` on top
    // of an already-loaded `XMCMAN`!
    let x_err = match sif_load_module("rom0:XMCMAN", "") {
        Ok(m) if is_resident_modres(m.modres) => match sif_load_module("rom0:XMCSERV", "") {
            Ok(s) if is_resident_modres(s.modres) => {
                MC_MODS_EPOCH.set(epoch);
                return Ok(());
            }
            Ok(s) => McRpcError::IoFailure(-320 - s.modres),
            Err(e) => map_sif(e),
        },
        Ok(m) => McRpcError::IoFailure(-310 - m.modres),
        Err(e) => map_sif(e),
    };

    // Only fall back to legacy `MCMAN`/`MCSERV` if `XMCMAN` itself failed to load (not found on Phat ROM).
    if matches!(x_err, McRpcError::IoFailure(code) if code > -300) {
        if let Ok(m) = sif_load_module("rom0:MCMAN", "") {
            if is_resident_modres(m.modres) {
                if let Ok(s) = sif_load_module("rom0:MCSERV", "") {
                    if is_resident_modres(s.modres) {
                        MC_MODS_EPOCH.set(epoch);
                        return Ok(());
                    }
                }
            }
        }
    }
    Err(x_err)
}

pub fn mc_init() -> Result<McServerKind, McRpcError> {
    let epoch = iop_reboot_count();
    let (cached_ep, cached_kind) = MC_INIT_STATE.get();
    if cached_ep == epoch && MC_CLIENT.is_bound() {
        return Ok(cached_kind);
    }

    sif_init_rpc().map_err(map_sif)?;
    let mut bound = MC_CLIENT.bind_once(MCSERV_RPC_ID).map_err(map_sif)?;
    if !bound {
        load_mc_irx_modules(epoch)?;
        // Let `XMCSERV` startup thread run `sceSifRegisterRpc(0x8000_0400)` before polling.
        for _ in 0..128 {
            mc_bind_backoff();
            if MC_CLIENT.bind_once(MCSERV_RPC_ID).map_err(map_sif)? {
                bound = true;
                break;
            }
        }
    }
    if !bound {
        return Err(McRpcError::BindFailed);
    }

    let mut desc = McDescParam::default();
    let stat = call_desc_stat(McServerKind::XMc, McRpcOp::Init, &desc)?;
    let detected = if stat.result != -5
        && stat.mcserv_version >= 0x205
        && stat.mcman_version >= 0x206
    {
        McServerKind::XMc
    } else {
        desc.offset = -217;
        call_desc_raw(McServerKind::OldMc, McRpcOp::Init, &desc, 4)?;
        McServerKind::OldMc
    };
    MC_INIT_STATE.set((epoch, detected));
    Ok(detected)
}

fn call_desc_stat(
    kind: McServerKind,
    op: McRpcOp,
    desc: &McDescParam,
) -> Result<McRpcStat, McRpcError> {
    MC_SEND.with_uncached(|send_uc, send_phys| {
        unsafe { write_volatile(send_uc.cast::<McDescParam>(), *desc) };
        MC_RECV.with_uncached(|recv_uc, recv_phys| {
            MC_CLIENT
                .call_bound_uncached(
                    mc_rpc_opcode(kind, op) as i32,
                    send_phys,
                    core::mem::size_of::<McDescParam>(),
                    recv_phys,
                    12,
                )
                .map_err(map_sif)?;
            Ok(unsafe { read_volatile(recv_uc.cast::<McRpcStat>()) })
        })
    })
}

fn call_desc_raw(
    kind: McServerKind,
    op: McRpcOp,
    desc: &McDescParam,
    recv_size: usize,
) -> Result<i32, McRpcError> {
    MC_SEND.with_uncached(|send_uc, send_phys| {
        unsafe { write_volatile(send_uc.cast::<McDescParam>(), *desc) };
        MC_RECV.with_uncached(|recv_uc, recv_phys| {
            MC_CLIENT
                .call_bound_uncached(
                    mc_rpc_opcode(kind, op) as i32,
                    send_phys,
                    core::mem::size_of::<McDescParam>(),
                    recv_phys,
                    recv_size,
                )
                .map_err(map_sif)?;
            Ok(unsafe { read_volatile(recv_uc.cast::<i32>()) })
        })
    })
}

fn call_name_raw(kind: McServerKind, op: McRpcOp, name: &McNameParam) -> Result<i32, McRpcError> {
    MC_SEND.with_uncached(|send_uc, send_phys| {
        unsafe { write_volatile(send_uc.cast::<McNameParam>(), *name) };
        MC_RECV.with_uncached(|recv_uc, recv_phys| {
            MC_CLIENT
                .call_bound_uncached(
                    mc_rpc_opcode(kind, op) as i32,
                    send_phys,
                    core::mem::size_of::<McNameParam>(),
                    recv_phys,
                    4,
                )
                .map_err(map_sif)?;
            Ok(unsafe { read_volatile(recv_uc.cast::<i32>()) })
        })
    })
}

pub fn mc_get_info(port: i32, slot: i32) -> Result<McCardInfo, McRpcError> {
    let kind = mc_init()?;
    MC_END.with_uncached(|end_uc, end_phys| {
        unsafe { write_volatile(end_uc.cast::<McEndParamNew>(), McEndParamNew::default()) };
        let desc = McDescParam {
            port,
            slot,
            size: 1,
            offset: 1,
            origin: 1,
            param: end_phys,
            ..McDescParam::default()
        };
        let res = call_desc_raw(kind, McRpcOp::GetInfo, &desc, 4)?;
        if res < -2 {
            return Err(McRpcError::from_mc_code(res));
        }
        let (card_type, free_clusters, formatted) = match kind {
            McServerKind::OldMc => {
                let p = unsafe { read_volatile(end_uc.cast::<McEndParamOld>()) };
                (McType::from_raw(p.val1), p.val2, p.val1 != 0 && res != -2)
            }
            McServerKind::XMc => {
                let p = unsafe { read_volatile(end_uc.cast::<McEndParamNew>()) };
                let ct = McType::from_raw(p.val1);
                // `XMCSERV` returns `res == -2` for unformatted cards (and `-1` when a new card was inserted
                // whose format status has not yet been reported unless `p.formatted != 0` or `free_clusters > 0`).
                let is_fmt = res != -2
                    && ct != McType::NoCard
                    && (res == 0 || p.formatted != 0 || p.val2 > 0);
                (ct, p.val2, is_fmt)
            }
        };
        Ok(McCardInfo {
            card_type,
            free_clusters,
            formatted,
            changed_since_last_poll: res == -1,
        })
    })
}

/// RAII Memory Card file descriptor guard that automatically closes the FD on drop.
pub struct McFile(i32);

impl McFile {
    pub fn open(port: i32, slot: i32, path: &str, mode: i32) -> Result<Self, McRpcError> {
        mc_open(port, slot, path, mode).map(Self)
    }

    #[inline]
    pub const fn fd(&self) -> i32 {
        self.0
    }
}

impl Drop for McFile {
    fn drop(&mut self) {
        let _ = mc_close(self.0);
    }
}

pub fn mc_open(port: i32, slot: i32, path: &str, mode: i32) -> Result<i32, McRpcError> {
    let kind = mc_init()?;
    let mut param = McNameParam {
        port,
        slot,
        flags: sanitize_mc_open_flags(mode),
        ..McNameParam::default()
    };
    copy_mc_path(path, &mut param.name)?;
    check_mc_status(call_name_raw(kind, McRpcOp::Open, &param)?)
}

pub fn mc_close(fd: i32) -> Result<(), McRpcError> {
    let kind = mc_init()?;
    let desc = McDescParam {
        fd,
        ..McDescParam::default()
    };
    check_mc_status(call_desc_raw(kind, McRpcOp::Close, &desc, 4)?).map(|_| ())
}

pub fn mc_seek(fd: i32, pos: SeekFrom) -> Result<i32, McRpcError> {
    let kind = mc_init()?;
    let (origin, offset) = pos.to_whence_and_offset();
    let desc = McDescParam {
        fd,
        offset,
        origin,
        ..McDescParam::default()
    };
    check_mc_status(call_desc_raw(kind, McRpcOp::Seek, &desc, 4)?)
}

pub fn mc_read(fd: i32, dst: &mut [u8]) -> Result<usize, McRpcError> {
    if dst.is_empty() {
        return Ok(0);
    }
    let kind = mc_init()?;
    let chunk = dst.len().min(MC_IO_CHUNK);
    MC_IO_DMA.with_uncached(|dma_uc_arr, dma_phys| {
        MC_END.with_uncached(|end_uc, end_phys| {
            // Clear full 192-byte end-param metadata before RPC so errors/aligned reads never copy stale fields.
            unsafe { write_volatile(end_uc.cast::<McEndParamNew>(), McEndParamNew::default()) };
            let desc = McDescParam {
                fd,
                size: chunk as i32,
                buffer: dma_phys,
                param: end_phys,
                ..McDescParam::default()
            };
            let res = call_desc_raw(kind, McRpcOp::Read, &desc, 4)?;
            let got = check_mc_status(res)? as usize;
            if got > 0 {
                match kind {
                    McServerKind::OldMc => {
                        let p = unsafe { read_volatile(end_uc.cast::<McEndParamOld>()) };
                        copy_unaligned_head_tail(
                            p.val1,
                            p.val2,
                            p.dest1,
                            p.dest2,
                            &p.src1,
                            &p.src2,
                            dma_phys as usize,
                            MC_IO_CHUNK,
                        );
                    }
                    McServerKind::XMc => {
                        let p = unsafe { read_volatile(end_uc.cast::<McEndParamNew>()) };
                        copy_unaligned_head_tail(
                            p.val1,
                            p.val2,
                            p.dest1,
                            p.dest2,
                            &p.src1,
                            &p.src2,
                            dma_phys as usize,
                            MC_IO_CHUNK,
                        );
                    }
                }
            }
            let n = got.min(chunk);
            unsafe {
                core::ptr::copy_nonoverlapping(dma_uc_arr.cast::<u8>(), dst.as_mut_ptr(), n)
            };
            Ok(n)
        })
    })
}

pub fn mc_write(fd: i32, src: &[u8]) -> Result<usize, McRpcError> {
    if src.is_empty() {
        return Ok(0);
    }
    let kind = mc_init()?;
    if src.len() < 17 {
        let mut d = McDescParam {
            fd,
            size: 0,
            origin: src.len() as i32,
            buffer: 0,
            ..McDescParam::default()
        };
        d.data[..src.len()].copy_from_slice(src);
        return check_mc_status(call_desc_raw(kind, McRpcOp::Write, &d, 4)?).map(|n| n as usize);
    }
    let chunk = src.len().min(MC_IO_CHUNK);
    MC_IO_DMA.with_uncached(|dma_uc_arr, dma_phys| {
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dma_uc_arr.cast::<u8>(), chunk) };
        let desc = McDescParam {
            fd,
            size: chunk as i32,
            origin: 0,
            buffer: dma_phys,
            ..McDescParam::default()
        };
        check_mc_status(call_desc_raw(kind, McRpcOp::Write, &desc, 4)?).map(|n| n as usize)
    })
}

pub fn mc_flush(fd: i32) -> Result<(), McRpcError> {
    let kind = mc_init()?;
    let desc = McDescParam {
        fd,
        ..McDescParam::default()
    };
    check_mc_status(call_desc_raw(kind, McRpcOp::Flush, &desc, 4)?).map(|_| ())
}

pub fn mc_mkdir(port: i32, slot: i32, path: &str) -> Result<(), McRpcError> {
    mc_open(port, slot, path, mc_attr::OPEN_MKDIR_FLAG).map(|_| ())
}

pub fn mc_delete(port: i32, slot: i32, path: &str) -> Result<(), McRpcError> {
    let kind = mc_init()?;
    let mut param = McNameParam {
        port,
        slot,
        flags: 0,
        ..McNameParam::default()
    };
    copy_mc_path(path, &mut param.name)?;
    check_mc_status(call_name_raw(kind, McRpcOp::Delete, &param)?).map(|_| ())
}

pub fn mc_get_dir(
    port: i32,
    slot: i32,
    pattern: &str,
    out: &mut [McDirEntry],
) -> Result<usize, McRpcError> {
    if out.is_empty() {
        return Ok(0);
    }
    let kind = mc_init()?;
    let cap = out.len().min(64);
    MC_DIR_DMA.with_uncached(|dma_uc_arr, dma_phys| {
        let dma_uc = dma_uc_arr.cast::<McDirEntry>();
        let mut param = McNameParam {
            port,
            slot,
            flags: 0,
            maxent: cap as i32,
            ptr: dma_phys,
            ..McNameParam::default()
        };
        copy_mc_path(pattern, &mut param.name)?;
        let n = check_mc_status(call_name_raw(kind, McRpcOp::GetDir, &param)?)?;
        let count = (n as usize).min(cap);
        for (i, slot_out) in out.iter_mut().take(count).enumerate() {
            *slot_out = unsafe { read_volatile(dma_uc.add(i)) };
        }
        Ok(count)
    })
}

pub fn mc_format(port: i32, slot: i32) -> Result<(), McRpcError> {
    let kind = mc_init()?;
    let desc = McDescParam {
        port,
        slot,
        ..McDescParam::default()
    };
    check_mc_status(call_desc_raw(kind, McRpcOp::Format, &desc, 4)?).map(|_| ())
}
