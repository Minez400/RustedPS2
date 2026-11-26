//! Pure-Rust `#![no_std]` EE SIFCMD, SIFRPC, and IOP `LOADFILE` client (`0x8000_0006`).
//! Struct layouts, packet IDs, and handshake sequences verified against `ps2sdk`:
//! `common/include/sifrpc-common.h`, `common/include/loadfile-common.h`,
//! `ee/kernel/src/sifcmd.c`, `ee/kernel/src/sifrpc.c`, and `ee/kernel/src/loadfile.c`.

use crate::sif::SifCmdHeader;

pub const RPC_PACKET_SIZE: usize = 64;
pub const PACKET_F_ALLOC: i32 = 0x01;
pub const LF_PATH_MAX: usize = 252;
pub const LF_ARG_MAX: usize = 252;
pub const LF_F_MOD_LOAD: i32 = 0;

/// Client RPC request header (`t_SifRpcHeader` in `sifrpc-common.h`, 16 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifRpcHeader {
    pub pkt_addr: u32,
    pub rpc_id: u32,
    pub sema_id: i32,
    pub mode: u32,
}

/// Client RPC binding handle (`t_SifRpcClientData` in `sifrpc-common.h`, 40 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifRpcClientData {
    pub hdr: SifRpcHeader,
    pub command: u32,
    pub buf: u32,
    pub cbuf: u32,
    pub end_function: u32,
    pub end_param: u32,
    pub server: u32,
}

/// Common RPC packet prefix (`t_SifRpcPktHeader`, 28 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifRpcPktHeader {
    pub sifcmd: SifCmdHeader,
    pub rec_id: i32,
    pub pkt_addr: u32,
    pub rpc_id: i32,
}

/// RPC server bind packet (`t_SifRpcBindPkt`, 36 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifRpcBindPkt {
    pub sifcmd: SifCmdHeader,
    pub rec_id: i32,
    pub pkt_addr: u32,
    pub rpc_id: i32,
    pub cd: u32,
    pub sid: u32,
}

/// RPC call packet (`t_SifRpcCallPkt`, 56 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifRpcCallPkt {
    pub sifcmd: SifCmdHeader,
    pub rec_id: i32,
    pub pkt_addr: u32,
    pub rpc_id: i32,
    pub cd: u32,
    pub rpc_number: i32,
    pub send_size: i32,
    pub recvbuf: u32,
    pub recv_size: i32,
    pub rmode: i32,
    pub sd: u32,
}

/// RPC completion packet sent from IOP (`t_SifRpcRendPkt`, 48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifRpcRendPkt {
    pub sifcmd: SifCmdHeader,
    pub rec_id: i32,
    pub pkt_addr: u32,
    pub rpc_id: i32,
    pub cd: u32,
    pub cid: u32,
    pub sd: u32,
    pub buf: u32,
    pub cbuf: u32,
}

/// IOP module load argument & return payload (`struct _lf_module_load_arg`, 512 bytes,
/// 64-byte aligned so it never shares an EE D-Cache line with adjacent `.bss` variables).
#[repr(C, align(64))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadFileModuleArg {
    pub arg_len_or_result: i32,
    pub modres: i32,
    pub path: [u8; LF_PATH_MAX],
    pub args: [u8; LF_ARG_MAX],
}

impl LoadFileModuleArg {
    pub const fn zeroed() -> Self {
        Self {
            arg_len_or_result: 0,
            modres: 0,
            path: [0u8; LF_PATH_MAX],
            args: [0u8; LF_ARG_MAX],
        }
    }
}

/// Errors returned by EE SIFRPC / LoadFile operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SifError {
    IopNotReady,
    RpcInitTimeout,
    DmacHandlerFailed,
    PacketExhausted,
    SemaphoreFailed,
    DmaFailed,
    BindTimeout,
    NotBound,
    ModuleLoadFailed(i32),
}

/// Populates a 512-byte `_lf_module_load_arg` payload safely on both host and EE.
pub fn build_loadfile_module_arg(path: &str, args: &str) -> LoadFileModuleArg {
    let mut out = LoadFileModuleArg::zeroed();
    let pbytes = path.as_bytes();
    let plen = pbytes.len().min(LF_PATH_MAX - 1);
    out.path[..plen].copy_from_slice(&pbytes[..plen]);
    out.path[plen] = 0;

    if !args.is_empty() {
        let abytes = args.as_bytes();
        let alen = abytes.len().min(LF_ARG_MAX);
        out.args[..alen].copy_from_slice(&abytes[..alen]);
        out.arg_len_or_result = alen as i32;
    }
    out
}

/// Result returned by `LoadFile` `LF_F_MOD_LOAD`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadModuleResult {
    pub module_id: i32,
    pub modres: i32,
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use core::cell::UnsafeCell;
    use core::ptr::{read_volatile, write_volatile};

    use ps2_hal::dmac::{CHCR_OFFSET, CHCR_STR_BIT, D_STAT};
    use ps2_hal::mmio::{to_dma_phys_addr, to_uncached_addr};
    use ps2_hal::syscall::{
        add_dmac_handler, create_sema, delete_sema, disable_dmac_channel, disable_interrupts,
        ee_sync, enable_dmac_channel, enable_interrupts, exit_handler, flush_cache,
        isif_set_dchain, isignal_sema, remove_dmac_handler, sif_get_reg, sif_set_dchain,
        sif_set_dma, sif_set_reg, spin_nops, wait_sema, CacheOp, EeSemaAttr, DMAC_SIF0,
        SIF_REG_SMFLAG, SIF_REG_SUBADDR, SIF_SYSREG_MAINADDR, SIF_SYSREG_RPCINIT,
        SIF_SYSREG_SUBADDR,
    };

    use super::*;
    use crate::sif::{
        SifDmaTransfer, SifServerId, D5_SIF0_IOP_TO_EE_BASE, DMAC_STAT_SIF0, SIF_CMD_CHANGE_SADDR,
        SIF_CMD_INIT_CMD, SIF_CMD_RPC_BIND, SIF_CMD_RPC_CALL, SIF_CMD_RPC_END, SIF_CMD_SET_SREG,
        SIF_DMA_ERT, SIF_DMA_INT_O, SIF_STAT_CMDINIT,
    };

    struct SyncCell<T>(UnsafeCell<T>);
    unsafe impl<T> Sync for SyncCell<T> {}
    impl<T> SyncCell<T> {
        const fn new(value: T) -> Self {
            Self(UnsafeCell::new(value))
        }
        #[inline]
        fn get(&self) -> *mut T {
            self.0.get()
        }
    }

    #[repr(C, align(64))]
    struct AlignedBuf<const N: usize>([u8; N]);

    #[repr(C, align(64))]
    struct CacheLine<T>(T);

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

    #[repr(C, align(64))]
    struct AlignedClientData(SifRpcClientData);

    const PKT_SLOTS: usize = 16;
    const INIT_SPIN_LIMIT: u32 = 2_000_000;
    const DMA_RETRY_LIMIT: u32 = 4096;

    static PKTBUF: SyncCell<AlignedBuf<128>> = SyncCell::new(AlignedBuf([0; 128]));
    static PKT_TABLE: SyncCell<AlignedBuf<{ PKT_SLOTS * RPC_PACKET_SIZE }>> =
        SyncCell::new(AlignedBuf([0; PKT_SLOTS * RPC_PACKET_SIZE]));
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
    static LOADFILE_CD: SyncCell<AlignedClientData> = SyncCell::new(AlignedClientData(
        SifRpcClientData {
            hdr: SifRpcHeader {
                pkt_addr: 0,
                rpc_id: 0,
                sema_id: -1,
                mode: 0,
            },
            command: 0,
            buf: 0,
            cbuf: 0,
            end_function: 0,
            end_param: 0,
            server: 0,
        },
    ));
    static LOADFILE_ARG: SyncCell<LoadFileModuleArg> =
        SyncCell::new(LoadFileModuleArg::zeroed());

    #[inline]
    fn spin_nop() {
        spin_nops();
    }

    #[inline]
    unsafe fn cmd_data_uc() -> *mut CmdData {
        to_uncached_addr(CMD_DATA.get() as usize) as *mut CmdData
    }

    /// SIF0 DMAC interrupt handler (`_SifCmdIntHandler` in `ps2sdk/ee/kernel/src/sifcmd.c`).
    /// Keeps interrupts masked across PKTBUF/BIOS table work until `exit_handler()` (`sync; ei`).
    unsafe extern "C" fn sif_cmd_int_handler(_channel: i32) -> i32 {
        let pktbuf_uc = to_uncached_addr(PKTBUF.get() as usize) as *mut u32;
        let word0 = unsafe { read_volatile(pktbuf_uc) };
        let psize = word0 & 0xFF;
        if psize == 0 {
            unsafe { exit_handler() };
            return 0;
        }

        let mut pkt = [0u32; 32];
        let copy_words = ((((psize + 30) >> 4).min(8)) * 4).min(32) as usize;
        for (i, slot) in pkt.iter_mut().take(copy_words).enumerate() {
            *slot = unsafe { read_volatile(pktbuf_uc.add(i)) };
        }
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
                let rend_ptr = pkt.as_ptr() as *const SifRpcRendPkt;
                let rend = unsafe { *rend_ptr };
                if rend.cd != 0 {
                    let cd_uc = to_uncached_addr(rend.cd as usize) as *mut SifRpcClientData;
                    if rend.cid == SIF_CMD_RPC_BIND {
                        unsafe {
                            write_volatile(&mut (*cd_uc).server, rend.sd);
                            write_volatile(&mut (*cd_uc).buf, rend.buf);
                            write_volatile(&mut (*cd_uc).cbuf, rend.cbuf);
                        }
                    }
                    let sema_id = unsafe { read_volatile(&(*cd_uc).hdr.sema_id) };
                    let pkt_addr = unsafe { read_volatile(&(*cd_uc).hdr.pkt_addr) };
                    if pkt_addr != 0 {
                        let p_uc =
                            to_uncached_addr(pkt_addr as usize) as *mut SifRpcPktHeader;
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
            _ => {}
        }

        unsafe { exit_handler() };
        0
    }

    fn alloc_rpc_packet() -> Option<*mut SifRpcPktHeader> {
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

    fn free_rpc_packet(pkt: *mut SifRpcPktHeader) {
        let p_uc = to_uncached_addr(pkt as usize) as *mut SifRpcPktHeader;
        unsafe {
            write_volatile(&mut (*p_uc).rpc_id, 0);
            let rec = read_volatile(&(*p_uc).rec_id);
            write_volatile(&mut (*p_uc).rec_id, rec & !PACKET_F_ALLOC);
        }
    }

    fn send_sif_cmd(
        cid: u32,
        opt: u32,
        pkt_uc: *mut u8,
        pkt_size: usize,
        extra_src_phys: u32,
        extra_dest_iop: u32,
        extra_size: usize,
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

        flush_cache(CacheOp::WritebackDcache);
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

        let _ = disable_interrupts();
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
            if (ps2_hal::mmio::read_u32(D5_SIF0_IOP_TO_EE_BASE + CHCR_OFFSET) & CHCR_STR_BIT)
                == 0
            {
                sif_set_dchain();
            }
            let hid = add_dmac_handler(DMAC_SIF0, sif_cmd_int_handler, 0);
            if hid < 0 {
                enable_interrupts();
                return Err(SifError::DmacHandlerFailed);
            }
            hid
        };
        enable_dmac_channel(DMAC_SIF0);
        enable_interrupts();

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

        unsafe { write_volatile(init_flag_uc, true) };
        Ok(())
    }

    /// Binds an IOP SIFRPC server ID into `cd` (`sceSifBindRpc`).
    /// Returns `Ok(true)` if server is active on IOP, `Ok(false)` if not loaded yet.
    pub fn sif_bind_rpc(cd: *mut SifRpcClientData, sid: u32) -> Result<bool, SifError> {
        sif_init_rpc()?;
        let pkt = alloc_rpc_packet().ok_or(SifError::PacketExhausted)?;
        let cd_uc = to_uncached_addr(cd as usize) as *mut SifRpcClientData;
        let bind_uc = pkt as *mut SifRpcBindPkt;
        let rpc_id = unsafe { read_volatile(&(*pkt).rpc_id) as u32 };

        let mut attr = EeSemaAttr {
            max_count: 1,
            init_count: 0,
            ..Default::default()
        };
        let sema_id = create_sema(&mut attr);
        if sema_id < 0 {
            free_rpc_packet(pkt);
            return Err(SifError::SemaphoreFailed);
        }

        unsafe {
            write_volatile(&mut (*cd_uc).command, 0);
            write_volatile(&mut (*cd_uc).server, 0);
            write_volatile(&mut (*cd_uc).buf, 0);
            write_volatile(&mut (*cd_uc).cbuf, 0);
            write_volatile(&mut (*cd_uc).hdr.pkt_addr, pkt as u32);
            write_volatile(&mut (*cd_uc).hdr.rpc_id, rpc_id);
            write_volatile(&mut (*cd_uc).hdr.sema_id, sema_id);
            write_volatile(&mut (*bind_uc).cd, cd_uc as u32);
            write_volatile(&mut (*bind_uc).sid, sid);
        }

        if let Err(err) = send_sif_cmd(SIF_CMD_RPC_BIND, 0, pkt as *mut u8, RPC_PACKET_SIZE, 0, 0, 0)
        {
            unsafe {
                write_volatile(&mut (*cd_uc).hdr.pkt_addr, 0);
                write_volatile(&mut (*cd_uc).hdr.sema_id, -1);
            }
            free_rpc_packet(pkt);
            let _ = delete_sema(sema_id);
            return Err(err);
        }

        let _ = wait_sema(sema_id);
        let _ = delete_sema(sema_id);
        Ok(unsafe { read_volatile(&(*cd_uc).server) } != 0)
    }

    /// Calls a bound IOP SIFRPC function synchronously (`sceSifCallRpc`).
    pub fn sif_call_rpc(
        cd: *const SifRpcClientData,
        rpc_number: i32,
        send_buf_phys: u32,
        send_size: usize,
        recv_buf_phys: u32,
        recv_size: usize,
    ) -> Result<(), SifError> {
        let cd_uc = to_uncached_addr(cd as usize) as *mut SifRpcClientData;
        let server = unsafe { read_volatile(&(*cd_uc).server) };
        let iop_buf = unsafe { read_volatile(&(*cd_uc).buf) };
        if server == 0 || iop_buf == 0 {
            return Err(SifError::NotBound);
        }

        let pkt = alloc_rpc_packet().ok_or(SifError::PacketExhausted)?;
        let call_uc = pkt as *mut SifRpcCallPkt;
        let rpc_id = unsafe { read_volatile(&(*pkt).rpc_id) as u32 };

        let mut attr = EeSemaAttr {
            max_count: 1,
            init_count: 0,
            ..Default::default()
        };
        let sema_id = create_sema(&mut attr);
        if sema_id < 0 {
            free_rpc_packet(pkt);
            return Err(SifError::SemaphoreFailed);
        }

        unsafe {
            write_volatile(&mut (*cd_uc).hdr.pkt_addr, pkt as u32);
            write_volatile(&mut (*cd_uc).hdr.rpc_id, rpc_id);
            write_volatile(&mut (*cd_uc).hdr.sema_id, sema_id);
            write_volatile(&mut (*cd_uc).end_function, 0);
            write_volatile(&mut (*cd_uc).end_param, 0);

            write_volatile(&mut (*call_uc).rpc_number, rpc_number);
            write_volatile(&mut (*call_uc).send_size, send_size as i32);
            write_volatile(&mut (*call_uc).recvbuf, recv_buf_phys);
            write_volatile(&mut (*call_uc).recv_size, recv_size as i32);
            write_volatile(&mut (*call_uc).rmode, 1);
            write_volatile(&mut (*call_uc).cd, cd_uc as u32);
            write_volatile(&mut (*call_uc).sd, server);
        }

        if let Err(err) = send_sif_cmd(
            SIF_CMD_RPC_CALL,
            0,
            pkt as *mut u8,
            RPC_PACKET_SIZE,
            send_buf_phys,
            iop_buf,
            send_size,
        ) {
            unsafe {
                write_volatile(&mut (*cd_uc).hdr.pkt_addr, 0);
                write_volatile(&mut (*cd_uc).hdr.sema_id, -1);
            }
            free_rpc_packet(pkt);
            let _ = delete_sema(sema_id);
            return Err(err);
        }

        let _ = wait_sema(sema_id);
        let _ = delete_sema(sema_id);
        Ok(())
    }

    /// Loads and starts an IOP IRX module (e.g. `rom0:XSIO2MAN`, `rom0:XPADMAN`) via `LOADFILE`.
    pub fn sif_load_module(path: &str, args: &str) -> Result<LoadModuleResult, SifError> {
        let lf_cd = LOADFILE_CD.get() as *mut SifRpcClientData;
        let lf_cd_uc = to_uncached_addr(lf_cd as usize) as *mut SifRpcClientData;
        if unsafe { read_volatile(&(*lf_cd_uc).server) } == 0 {
            let mut bound = false;
            for _ in 0..32 {
                if sif_bind_rpc(lf_cd, SifServerId::LoadFile as u32)? {
                    bound = true;
                    break;
                }
                spin_nop();
            }
            if !bound {
                return Err(SifError::BindTimeout);
            }
        }

        let payload = build_loadfile_module_arg(path, args);
        let arg_ptr = LOADFILE_ARG.get();
        let arg_uc = to_uncached_addr(arg_ptr as usize) as *mut LoadFileModuleArg;
        let arg_phys = to_dma_phys_addr(arg_ptr as usize);
        unsafe { write_volatile(arg_uc, payload) };

        sif_call_rpc(
            lf_cd,
            LF_F_MOD_LOAD,
            arg_phys,
            core::mem::size_of::<LoadFileModuleArg>(),
            arg_phys,
            8,
        )?;

        let result = unsafe { read_volatile(&(*arg_uc).arg_len_or_result) };
        let modres = unsafe { read_volatile(&(*arg_uc).modres) };
        if result < 0 {
            return Err(SifError::ModuleLoadFailed(result));
        }
        Ok(LoadModuleResult {
            module_id: result,
            modres,
        })
    }
}
