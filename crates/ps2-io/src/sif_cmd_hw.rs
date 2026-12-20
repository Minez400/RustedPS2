//! Low-level EE SIFCMD interrupt handler, packet pool, and IOP reset primitives (`#![no_std]`).

#![cfg(target_arch = "mips")]

use core::cell::UnsafeCell;
use core::ptr::{read_volatile, write_volatile};

use ps2_hal::dmac::{CHCR_OFFSET, CHCR_STR_BIT, D_STAT};
use ps2_hal::mmio::{to_dma_phys_addr, to_uncached_addr};
use ps2_hal::syscall::{
    add_dmac_handler, disable_dmac_channel, disable_interrupts, ee_sync, enable_dmac_channel,
    enable_interrupts, exit_handler, flush_cache, isif_set_dchain, isif_set_dma, isignal_sema,
    remove_dmac_handler, sif_get_reg, sif_set_dchain, sif_set_dma, sif_set_reg, spin_nops,
    CacheOp, DMAC_SIF0, SIF_REG_SMFLAG, SIF_REG_SUBADDR, SIF_SYSREG_MAINADDR, SIF_SYSREG_RPCINIT,
    SIF_SYSREG_SUBADDR,
};

use crate::sif::{
    SifCmdHeader, SifDmaTransfer, D5_SIF0_IOP_TO_EE_BASE, DMAC_STAT_SIF0, SIF_CMD_CHANGE_SADDR,
    SIF_CMD_INIT_CMD, SIF_CMD_RPC_CALL, SIF_CMD_RPC_END, SIF_CMD_RPC_RDATA, SIF_CMD_SET_SREG,
    SIF_DMA_ERT, SIF_DMA_INT_O, SIF_STAT_CMDINIT, SIF_STAT_SIFINIT,
};
use crate::sif_rpc::{
    SifError, SifRpcClientData, SifRpcOtherDataPkt, SifRpcPktHeader, SifRpcRendPkt, PACKET_F_ALLOC,
    RPC_PACKET_SIZE,
};

pub struct SyncCell<T>(UnsafeCell<T>);
unsafe impl<T> Sync for SyncCell<T> {}
impl<T> SyncCell<T> {
    pub const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }
    #[inline]
    pub fn get(&self) -> *mut T {
        self.0.get()
    }
}

#[repr(C, align(64))]
struct AlignedBuf<const N: usize>([u8; N]);

#[repr(C, align(64))]
pub(crate) struct CacheLine<T>(pub T);

/// Mirrors `struct cmd_data` in `ps2sdk/ee/kernel/src/sifcmd.c` for `SIF_SYSREG_MAINADDR`.
#[repr(C, align(64))]
struct CmdData {
    pktbuf: u32,
    unused: u32,
    iopbuf: u32,
    sys_cmd_handlers: u32,
    nr_sys_handlers: u32,
    usr_cmd_handlers: u32,
    nr_usr_handlers: u32,
    sregs: u32,
}

const PKT_SLOTS: usize = 16;
const RDATA_SLOTS: usize = 32;
const INIT_SPIN_LIMIT: u32 = 2_000_000;
const DMA_RETRY_LIMIT: u32 = 4096;

static PKTBUF: SyncCell<AlignedBuf<128>> = SyncCell::new(AlignedBuf([0; 128]));
static PKT_TABLE: SyncCell<AlignedBuf<{ PKT_SLOTS * RPC_PACKET_SIZE }>> =
    SyncCell::new(AlignedBuf([0; PKT_SLOTS * RPC_PACKET_SIZE]));
static RDATA_TABLE: SyncCell<AlignedBuf<{ RDATA_SLOTS * RPC_PACKET_SIZE }>> =
    SyncCell::new(AlignedBuf([0; RDATA_SLOTS * RPC_PACKET_SIZE]));
static RDATA_IDX: SyncCell<CacheLine<usize>> = SyncCell::new(CacheLine(0));
static CMD_SEND_PKT: SyncCell<AlignedBuf<64>> = SyncCell::new(AlignedBuf([0; 64]));
static RPC_INIT_PKT: SyncCell<AlignedBuf<64>> = SyncCell::new(AlignedBuf([0; 64]));
static SREGS: SyncCell<CacheLine<[u32; 32]>> = SyncCell::new(CacheLine([0; 32]));
static CMD_DATA: SyncCell<CmdData> = SyncCell::new(CmdData {
    pktbuf: 0,
    unused: 0,
    iopbuf: 0,
    sys_cmd_handlers: 0,
    nr_sys_handlers: 32,
    usr_cmd_handlers: 0,
    nr_usr_handlers: 0,
    sregs: 0,
});
static RPC_PID: SyncCell<CacheLine<i32>> = SyncCell::new(CacheLine(1));
static SIF_INITIALIZED: SyncCell<CacheLine<bool>> = SyncCell::new(CacheLine(false));
static IOP_REBOOT_COUNT: SyncCell<CacheLine<u32>> = SyncCell::new(CacheLine(0));
static SIF0_HANDLER_ID: SyncCell<CacheLine<i32>> = SyncCell::new(CacheLine(-1));
static RESET_PKT: SyncCell<crate::iop::SifCmdResetData> =
    SyncCell::new(crate::iop::SifCmdResetData::zeroed());

#[inline]
pub(crate) fn spin_nop() {
    spin_nops();
}

#[inline]
unsafe fn cmd_data_uc() -> *mut CmdData {
    to_uncached_addr(CMD_DATA.get() as usize) as *mut CmdData
}

/// SIF0 DMAC interrupt handler (`_SifCmdIntHandler` in `ps2sdk/ee/kernel/src/sifcmd.c`).
unsafe extern "C" fn sif_cmd_int_handler(_channel: i32) -> i32 {
    let pktbuf_uc = to_uncached_addr(PKTBUF.get() as usize) as *mut u32;
    let word0 = unsafe { read_volatile(pktbuf_uc) };
    let psize = word0 & 0xFF;
    if psize == 0 {
        unsafe { exit_handler() };
        return 0;
    }

    #[repr(C, align(16))]
    struct AlignedPkt([u32; 32]);

    let mut pkt_buf = AlignedPkt([0u32; 32]);
    let copy_words = ((((psize + 30) >> 4).min(8)) * 4).min(32) as usize;
    for (i, slot) in pkt_buf.0.iter_mut().take(copy_words).enumerate() {
        *slot = unsafe { read_volatile(pktbuf_uc.add(i)) };
    }
    let pkt = &pkt_buf.0;
    unsafe {
        write_volatile(pktbuf_uc, 0);
        isif_set_dchain();
    }

    let cid = pkt[2];
    match cid {
        SIF_CMD_CHANGE_SADDR => unsafe {
            write_volatile(&mut (*cmd_data_uc()).iopbuf, pkt[4]);
        },
        SIF_CMD_SET_SREG => {
            let idx = pkt[4] as usize;
            let val = pkt[5];
            if idx < 32 {
                let sregs_uc = to_uncached_addr(SREGS.get() as usize) as *mut u32;
                unsafe { write_volatile(sregs_uc.add(idx), val) };
            }
        }
        SIF_CMD_RPC_END => {
            let rend_ptr = (&raw const pkt_buf) as *const SifRpcRendPkt;
            let rend = unsafe { *rend_ptr };
            if rend.cd != 0 {
                let cd_uc = to_uncached_addr(rend.cd as usize) as *mut SifRpcClientData;
                if rend.cid == SIF_CMD_RPC_CALL {
                    let end_fn = unsafe { read_volatile(&(*cd_uc).end_function) };
                    let end_param = unsafe { read_volatile(&(*cd_uc).end_param) };
                    if end_fn != 0 {
                        let cb: unsafe extern "C" fn(u32) =
                            unsafe { core::mem::transmute(end_fn as usize) };
                        unsafe { cb(end_param) };
                    }
                } else if rend.cid == crate::sif::SIF_CMD_RPC_BIND {
                    unsafe {
                        write_volatile(&mut (*cd_uc).server, rend.sd);
                        write_volatile(&mut (*cd_uc).buf, rend.buf);
                        write_volatile(&mut (*cd_uc).cbuf, rend.cbuf);
                    }
                }
                let sema_id = unsafe { read_volatile(&(*cd_uc).hdr.sema_id) };
                let pkt_addr = unsafe { read_volatile(&(*cd_uc).hdr.pkt_addr) };
                if pkt_addr != 0 {
                    let p_uc = to_uncached_addr(pkt_addr as usize) as *mut SifRpcPktHeader;
                    unsafe {
                        write_volatile(&mut (*p_uc).rpc_id, 0);
                        let rec = read_volatile(&(*p_uc).rec_id);
                        write_volatile(&mut (*p_uc).rec_id, rec & !PACKET_F_ALLOC);
                    }
                }
                unsafe {
                    write_volatile(&mut (*cd_uc).hdr.pkt_addr, 0);
                    write_volatile(&mut (*cd_uc).hdr.sema_id, -1);
                }
                if sema_id >= 0 {
                    let _ = unsafe { isignal_sema(sema_id) };
                }
            }
        }
        SIF_CMD_RPC_RDATA => unsafe {
            handle_rpc_rdata(&pkt_buf.0);
        },
        _ => {}
    }

    unsafe { exit_handler() };
    0
}

unsafe fn handle_rpc_rdata(pkt: &[u32; 32]) {
    let rdata = unsafe { core::ptr::read_unaligned(pkt.as_ptr() as *const SifRpcOtherDataPkt) };
    let iopbuf = unsafe { read_volatile(&(*cmd_data_uc()).iopbuf) };
    if iopbuf == 0 {
        return;
    }

    let idx_uc = to_uncached_addr(RDATA_IDX.get() as usize) as *mut usize;
    let idx = unsafe { read_volatile(idx_uc) } % RDATA_SLOTS;
    unsafe { write_volatile(idx_uc, (idx + 1) % RDATA_SLOTS) };
    let rend_uc =
        to_uncached_addr(RDATA_TABLE.get() as usize + idx * RPC_PACKET_SIZE) as *mut SifRpcRendPkt;

    let has_extra = rdata.size > 0 && rdata.src != 0 && rdata.dest != 0;
    let extra_size = if has_extra { rdata.size as u32 } else { 0 };
    let extra_dest = if has_extra { rdata.dest } else { 0 };
    let header = SifCmdHeader::new(
        RPC_PACKET_SIZE as u32,
        extra_size,
        extra_dest,
        SIF_CMD_RPC_END,
    );
    unsafe {
        write_volatile(
            rend_uc,
            SifRpcRendPkt {
                sifcmd: header,
                rec_id: 0,
                pkt_addr: rdata.pkt_addr,
                rpc_id: 0,
                cd: rdata.recvbuf,
                cid: SIF_CMD_RPC_RDATA,
                sd: 0,
                buf: 0,
                cbuf: 0,
            },
        );
    }

    let mut dmat = [SifDmaTransfer {
        src_ee_phys: 0,
        dst_iop_addr: 0,
        size_bytes: 0,
        attr: 0,
    }; 2];
    let mut count = 0usize;
    if has_extra {
        dmat[count] = SifDmaTransfer {
            src_ee_phys: to_dma_phys_addr(rdata.src as usize),
            dst_iop_addr: extra_dest,
            size_bytes: extra_size,
            attr: 0,
        };
        count += 1;
    }
    dmat[count] = SifDmaTransfer {
        src_ee_phys: to_dma_phys_addr(rend_uc as usize),
        dst_iop_addr: iopbuf,
        size_bytes: RPC_PACKET_SIZE as u32,
        attr: (SIF_DMA_ERT | SIF_DMA_INT_O) as u32,
    };
    count += 1;

    ee_sync();
    for _ in 0..DMA_RETRY_LIMIT {
        if unsafe { isif_set_dma(dmat.as_ptr().cast(), count as i32) } != 0 {
            return;
        }
        spin_nop();
    }
}

pub(crate) fn alloc_rpc_packet() -> Option<*mut SifRpcPktHeader> {
    let was = disable_interrupts();
    let base_uc = to_uncached_addr(PKT_TABLE.get() as usize);
    for rid in 0..PKT_SLOTS {
        let p_uc = (base_uc + rid * RPC_PACKET_SIZE) as *mut SifRpcPktHeader;
        let rec_id = unsafe { read_volatile(&(*p_uc).rec_id) };
        if (rec_id & PACKET_F_ALLOC) == 0 {
            let pid_ptr = to_uncached_addr(RPC_PID.get() as usize) as *mut i32;
            let mut pid = unsafe { read_volatile(pid_ptr) };
            if pid <= 0 {
                pid = 1;
            }
            let next_pid = if pid == i32::MAX { 1 } else { pid + 1 };
            unsafe {
                write_volatile(pid_ptr, next_pid);
                write_volatile(&mut (*p_uc).rec_id, ((rid as i32) << 16) | 0x04 | PACKET_F_ALLOC);
                write_volatile(&mut (*p_uc).rpc_id, pid);
                write_volatile(&mut (*p_uc).pkt_addr, to_uncached_addr(p_uc as usize) as u32);
            }
            if was {
                enable_interrupts();
            }
            return Some(p_uc);
        }
    }
    if was {
        enable_interrupts();
    }
    None
}

pub(crate) fn free_rpc_packet(pkt: *mut SifRpcPktHeader) {
    let p_uc = to_uncached_addr(pkt as usize) as *mut SifRpcPktHeader;
    ps2_hal::critical::without_interrupts(|| unsafe {
        write_volatile(&mut (*p_uc).rpc_id, 0);
        let rec = read_volatile(&(*p_uc).rec_id);
        write_volatile(&mut (*p_uc).rec_id, rec & !PACKET_F_ALLOC);
    });
}

pub(crate) fn send_sif_cmd(
    cid: u32,
    opt: u32,
    pkt_uc: *mut u8,
    pkt_size: usize,
    extra_src_phys: u32,
    extra_dest_iop: u32,
    extra_size: usize,
) -> Result<(), SifError> {
    send_sif_cmd_inner(
        cid,
        opt,
        pkt_uc,
        pkt_size,
        extra_src_phys,
        extra_dest_iop,
        extra_size,
        true,
    )
}

/// Sends a SIF command whose `pkt_uc` and `extra_src` are already visible in RAM (uncached/UCAB),
/// avoiding a full 8 KB EE D-cache writeback before `SifSetDma`.
pub(crate) fn send_sif_cmd_uncached(
    cid: u32,
    opt: u32,
    pkt_uc: *mut u8,
    pkt_size: usize,
    extra_src_phys: u32,
    extra_dest_iop: u32,
    extra_size: usize,
) -> Result<(), SifError> {
    send_sif_cmd_inner(
        cid,
        opt,
        pkt_uc,
        pkt_size,
        extra_src_phys,
        extra_dest_iop,
        extra_size,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn send_sif_cmd_inner(
    cid: u32,
    opt: u32,
    pkt_uc: *mut u8,
    pkt_size: usize,
    extra_src_phys: u32,
    extra_dest_iop: u32,
    extra_size: usize,
    flush_dcache: bool,
) -> Result<(), SifError> {
    let iopbuf = unsafe { read_volatile(&(*cmd_data_uc()).iopbuf) };
    if iopbuf == 0 {
        return Err(SifError::IopNotReady);
    }

    let header = pkt_uc as *mut SifCmdHeader;
    let dsize = if extra_size > 0 { extra_size as u32 } else { 0 };
    let dest = if extra_size > 0 { extra_dest_iop } else { 0 };
    unsafe {
        write_volatile(
            header,
            SifCmdHeader::new(pkt_size as u32, dsize, dest, cid).with_opt(opt),
        );
    }

    let mut dmat = [SifDmaTransfer {
        src_ee_phys: 0,
        dst_iop_addr: 0,
        size_bytes: 0,
        attr: 0,
    }; 2];
    let mut count = 0usize;
    if extra_size > 0 {
        dmat[count] = SifDmaTransfer {
            src_ee_phys: extra_src_phys,
            dst_iop_addr: extra_dest_iop,
            size_bytes: extra_size as u32,
            attr: 0,
        };
        count += 1;
    }
    dmat[count] = SifDmaTransfer {
        src_ee_phys: to_dma_phys_addr(pkt_uc as usize),
        dst_iop_addr: iopbuf,
        size_bytes: pkt_size as u32,
        attr: (SIF_DMA_ERT | SIF_DMA_INT_O) as u32,
    };
    count += 1;

    if flush_dcache {
        flush_cache(CacheOp::WritebackDcache);
    }
    ee_sync();

    for _ in 0..DMA_RETRY_LIMIT {
        let tr = unsafe { sif_set_dma(dmat.as_ptr().cast(), count as i32) };
        if tr != 0 {
            return Ok(());
        }
        spin_nop();
    }
    Err(SifError::DmaFailed)
}

/// Initializes EE SIFCMD handler and SIFRPC protocol with IOP (idempotent).
pub fn sif_init_rpc() -> Result<(), SifError> {
    let init_flag_uc = to_uncached_addr(SIF_INITIALIZED.get() as usize) as *mut bool;
    if unsafe { read_volatile(init_flag_uc) } {
        return Ok(());
    }

    let was_enabled = disable_interrupts();
    flush_cache(CacheOp::WritebackDcache);

    let pktbuf_uc = to_uncached_addr(PKTBUF.get() as usize) as *mut u8;
    let pkt_table_uc = to_uncached_addr(PKT_TABLE.get() as usize) as *mut u8;
    let sregs_uc = to_uncached_addr(SREGS.get() as usize) as *mut u32;
    unsafe {
        for i in 0..128 {
            write_volatile(pktbuf_uc.add(i), 0);
        }
        for i in 0..(PKT_SLOTS * RPC_PACKET_SIZE) {
            write_volatile(pkt_table_uc.add(i), 0);
        }
        for i in 0..32 {
            write_volatile(sregs_uc.add(i), 0);
        }
        let cd_uc = cmd_data_uc();
        write_volatile(&mut (*cd_uc).pktbuf, pktbuf_uc as u32);
        write_volatile(&mut (*cd_uc).iopbuf, 0);
        write_volatile(&mut (*cd_uc).sregs, sregs_uc as u32);
    }

    let hid = unsafe {
        if (ps2_hal::mmio::read_u32(D_STAT) & DMAC_STAT_SIF0) != 0 {
            ps2_hal::mmio::write_u32(D_STAT, DMAC_STAT_SIF0);
        }
        if (ps2_hal::mmio::read_u32(D5_SIF0_IOP_TO_EE_BASE + CHCR_OFFSET) & CHCR_STR_BIT) == 0 {
            sif_set_dchain();
        }
        let hid = add_dmac_handler(DMAC_SIF0, sif_cmd_int_handler, 0);
        if hid < 0 {
            if was_enabled {
                enable_interrupts();
            }
            return Err(SifError::DmacHandlerFailed);
        }
        hid
    };
    enable_dmac_channel(DMAC_SIF0);
    if was_enabled {
        enable_interrupts();
    }

    let cleanup_dmac = || {
        let _ = disable_dmac_channel(DMAC_SIF0);
        let _ = remove_dmac_handler(DMAC_SIF0, hid);
    };

    let send_pkt_uc = to_uncached_addr(CMD_SEND_PKT.get() as usize) as *mut u8;
    let existing_sub = sif_get_reg(SIF_SYSREG_SUBADDR) as u32;
    if existing_sub != 0 {
        let _ = sif_set_reg(SIF_SYSREG_MAINADDR, CMD_DATA.get() as i32);
        unsafe {
            write_volatile(&mut (*cmd_data_uc()).iopbuf, existing_sub);
            write_volatile(send_pkt_uc.add(16) as *mut u32, pktbuf_uc as u32);
        }
        if let Err(err) = send_sif_cmd(SIF_CMD_CHANGE_SADDR, 0, send_pkt_uc, 32, 0, 0, 0) {
            cleanup_dmac();
            return Err(err);
        }
    } else {
        let mut ready = false;
        for _ in 0..INIT_SPIN_LIMIT {
            if (sif_get_reg(SIF_REG_SMFLAG) as u32 & SIF_STAT_CMDINIT) != 0 {
                ready = true;
                break;
            }
            spin_nop();
        }
        if !ready {
            cleanup_dmac();
            return Err(SifError::IopNotReady);
        }
        let subaddr = sif_get_reg(SIF_REG_SUBADDR);
        let _ = sif_set_reg(SIF_SYSREG_SUBADDR, subaddr);
        let _ = sif_set_reg(SIF_SYSREG_MAINADDR, CMD_DATA.get() as i32);
        unsafe {
            write_volatile(&mut (*cmd_data_uc()).iopbuf, subaddr as u32);
            write_volatile(send_pkt_uc.add(16) as *mut u32, pktbuf_uc as u32);
        }
        if let Err(err) = send_sif_cmd(SIF_CMD_INIT_CMD, 0, send_pkt_uc, 32, 0, 0, 0) {
            cleanup_dmac();
            return Err(err);
        }
    }

    if sif_get_reg(SIF_SYSREG_RPCINIT) == 0 {
        let rpc_init_pkt_uc = to_uncached_addr(RPC_INIT_PKT.get() as usize) as *mut u8;
        if let Err(err) = send_sif_cmd(SIF_CMD_INIT_CMD, 1, rpc_init_pkt_uc, 16, 0, 0, 0) {
            cleanup_dmac();
            return Err(err);
        }
        let mut rpc_ready = false;
        for _ in 0..INIT_SPIN_LIMIT {
            if unsafe { read_volatile(sregs_uc) } != 0 {
                rpc_ready = true;
                break;
            }
            spin_nop();
        }
        if !rpc_ready {
            cleanup_dmac();
            return Err(SifError::RpcInitTimeout);
        }
        let _ = sif_set_reg(SIF_SYSREG_RPCINIT, 1);
    }

    unsafe {
        write_volatile(
            to_uncached_addr(SIF0_HANDLER_ID.get() as usize) as *mut i32,
            hid,
        );
        write_volatile(init_flag_uc, true);
    }
    Ok(())
}

/// Returns the number of IOP resets triggered in this session so clients re-bind stale servers.
#[inline]
pub fn iop_reboot_count() -> u32 {
    let ptr = to_uncached_addr(IOP_REBOOT_COUNT.get() as usize) as *const u32;
    unsafe { read_volatile(ptr) }
}

/// Shuts down active SIFRPC state and unregisters our SIF0 handler before an IOP reboot.
pub fn sif_exit_rpc() {
    let init_flag_uc = to_uncached_addr(SIF_INITIALIZED.get() as usize) as *mut bool;
    let hid_uc = to_uncached_addr(SIF0_HANDLER_ID.get() as usize) as *mut i32;
    let hid = unsafe { read_volatile(hid_uc) };
    if hid >= 0 {
        let _ = disable_dmac_channel(DMAC_SIF0);
        let _ = remove_dmac_handler(DMAC_SIF0, hid);
        unsafe { write_volatile(hid_uc, -1) };
    }
    unsafe { write_volatile(init_flag_uc, false) };
}

/// Sends an IOP reset packet (`SifIopReset` in `ps2sdk/ee/kernel/src/iopcontrol.c`).
pub fn sif_iop_reset(arg: &str, mode: i32) -> Result<(), SifError> {
    const SIF_STAT_BOOTEND: i32 = 0x0004_0000;
    const SIF_CMD_RESET_CMD: u32 = 0x8000_0003;

    sif_init_rpc()?;
    let subaddr = sif_get_reg(SIF_SYSREG_SUBADDR) as u32;
    if subaddr == 0 {
        return Err(SifError::IopNotReady);
    }

    let pkt_uc = to_uncached_addr(RESET_PKT.get() as usize) as *mut crate::iop::SifCmdResetData;
    let mut pkt = crate::iop::SifCmdResetData::zeroed();
    pkt.set_arg(arg);
    pkt.mode = mode;
    pkt.header = crate::sif::SifCmdHeader::new(
        core::mem::size_of::<crate::iop::SifCmdResetData>() as u32,
        0,
        0,
        SIF_CMD_RESET_CMD,
    );
    unsafe { write_volatile(pkt_uc, pkt) };

    flush_cache(CacheOp::WritebackDcache);
    ee_sync();

    let dmat = SifDmaTransfer {
        src_ee_phys: to_dma_phys_addr(pkt_uc as usize),
        dst_iop_addr: subaddr,
        size_bytes: core::mem::size_of::<crate::iop::SifCmdResetData>() as u32,
        attr: (SIF_DMA_ERT | SIF_DMA_INT_O) as u32,
    };

    let _ = sif_set_reg(SIF_REG_SMFLAG, SIF_STAT_BOOTEND);
    let tr = unsafe { sif_set_dma((&raw const dmat).cast(), 1) };
    if tr == 0 {
        return Err(SifError::DmaFailed);
    }

    let _ = sif_set_reg(SIF_REG_SMFLAG, SIF_STAT_SIFINIT as i32);
    let _ = sif_set_reg(SIF_REG_SMFLAG, SIF_STAT_CMDINIT as i32);
    let _ = sif_set_reg(SIF_SYSREG_RPCINIT, 0);
    let _ = sif_set_reg(SIF_SYSREG_SUBADDR, 0);

    let epoch_uc = to_uncached_addr(IOP_REBOOT_COUNT.get() as usize) as *mut u32;
    let next = unsafe { read_volatile(epoch_uc) }.wrapping_add(1);
    unsafe { write_volatile(epoch_uc, next) };
    sif_exit_rpc();
    Ok(())
}

/// Returns `true` once the IOP reports reboot completion (`SIF_STAT_BOOTEND`).
#[inline]
pub fn sif_iop_sync() -> bool {
    const SIF_STAT_BOOTEND: i32 = 0x0004_0000;
    (sif_get_reg(SIF_REG_SMFLAG) & SIF_STAT_BOOTEND) != 0
}
