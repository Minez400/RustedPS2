//! Hardware MIPS EE SIFRPC client operations (`sif_bind_rpc`, `sif_call_rpc`, `sif_load_module`, `sif_get_other_data`).

#![cfg(target_arch = "mips")]

pub mod hw {
    use core::ptr::{read_volatile, write_volatile};

    use ps2_hal::critical::{without_interrupts, CriticalBorrowCell};
    use ps2_hal::mmio::{to_dma_phys_addr, to_ucab_addr, to_uncached_addr};
    use ps2_hal::syscall::{
        create_sema, delete_sema, flush_cache, wait_sema, CacheOp, EeSemaAttr,
    };

    use crate::sif::{
        SifCmdHeader, SifServerId, SIF_CMD_RPC_BIND, SIF_CMD_RPC_CALL,
    };
    pub(crate) use crate::sif_cmd_hw::{CacheLine, SyncCell};
    use crate::sif_cmd_hw::{
        alloc_rpc_packet, free_rpc_packet, send_sif_cmd, send_sif_cmd_uncached, spin_nop,
    };
    pub use crate::sif_cmd_hw::{iop_reboot_count, sif_exit_rpc, sif_init_rpc, sif_iop_reset, sif_iop_sync};
    use crate::sif_rpc::{
        build_loadfile_module_arg, LoadFileModuleArg, LoadModuleResult, SifError, SifRpcBindPkt,
        SifRpcCallPkt, SifRpcClientData, SifRpcHeader, LF_F_MOD_LOAD, RPC_PACKET_SIZE,
    };

    #[repr(C, align(64))]
    struct AlignedRpcHeader(SifRpcHeader);

    #[repr(C, align(64))]
    struct AlignedRdataBounce([u8; 256]);

    static LOADFILE_CLIENT: SifRpcClient = SifRpcClient::new();
    static LOADFILE_ARG: AlignedDmaBuf<LoadFileModuleArg> =
        AlignedDmaBuf::new(LoadFileModuleArg::zeroed());
    static RDATA_HDR: SyncCell<AlignedRpcHeader> = SyncCell::new(AlignedRpcHeader(SifRpcHeader {
        pkt_addr: 0,
        rpc_id: 0,
        sema_id: -1,
        mode: 0,
    }));
    static RDATA_BOUNCE: SyncCell<AlignedRdataBounce> = SyncCell::new(AlignedRdataBounce([0; 256]));
    /// Persistent EE kernel semaphore reused across synchronous SIFRPC calls to avoid
    /// `CreateSema` + `DeleteSema` syscall churn on every RPC.
    static SYNC_RPC_SEMA: SyncCell<CacheLine<i32>> = SyncCell::new(CacheLine(-1));
    static SYNC_SEMA_BUSY: SyncCell<CacheLine<bool>> = SyncCell::new(CacheLine(false));

    struct RpcSemaGuard {
        id: i32,
        ephemeral: bool,
    }

    /// Guarantees `T` starts on a 64-byte cache-line boundary and occupies whole 64-byte cache
    /// lines so `CriticalBorrowCell::busy` never shares a cache line with IOP DMA memory.
    #[repr(C, align(64))]
    struct CacheAligned<T>(T);

    /// 64-byte-aligned static DMA bounce buffer guarded against concurrent/re-entrant borrows.
    #[repr(C, align(64))]
    pub(crate) struct AlignedDmaBuf<T> {
        inner: CriticalBorrowCell<CacheAligned<T>>,
    }

    impl<T> AlignedDmaBuf<T> {
        pub const fn new(value: T) -> Self {
            Self {
                inner: CriticalBorrowCell::new(CacheAligned(value)),
            }
        }

        /// Executes `f(uncached_ptr, phys_addr)` with exclusive access to the 64B-aligned buffer.
        #[inline]
        pub fn with_uncached<R>(&self, f: impl FnOnce(*mut T, u32) -> R) -> R {
            self.inner.with(|val| {
                let ptr = &raw mut val.0;
                let uc = to_uncached_addr(ptr as usize) as *mut T;
                let phys = to_dma_phys_addr(ptr as usize);
                f(uc, phys)
            })
        }

        /// Executes `f(ucab_ptr, uncached_ptr, phys_addr)` with exclusive access.
        #[inline]
        pub fn with_ucab<R>(&self, f: impl FnOnce(*mut T, *mut T, u32) -> R) -> R {
            self.inner.with(|val| {
                let ptr = &raw mut val.0;
                let ucab = to_ucab_addr(ptr as usize) as *mut T;
                let uc = to_uncached_addr(ptr as usize) as *mut T;
                let phys = to_dma_phys_addr(ptr as usize);
                f(ucab, uc, phys)
            })
        }

        /// Executes `f(&mut T, phys_addr)` with exclusive cached access.
        #[inline]
        pub fn with_cached<R>(&self, f: impl FnOnce(&mut T, u32) -> R) -> R {
            self.inner.with(|val| {
                let phys = to_dma_phys_addr((&raw mut val.0) as usize);
                f(&mut val.0, phys)
            })
        }
    }

    /// Epoch-aware, exclusive SIFRPC client handle eliminating repeated `AlignedCd` + `*_EPOCH` boilerplate
    /// and ensuring stale IOP server pointers are always rebound after IOP reboots.
    #[repr(C, align(64))]
    pub(crate) struct SifRpcClient {
        inner: CriticalBorrowCell<SifRpcClientState>,
    }

    #[repr(C, align(64))]
    struct SifRpcClientState {
        cd: SifRpcClientData,
        epoch: u32,
    }

    impl SifRpcClient {
        pub const fn new() -> Self {
            Self {
                inner: CriticalBorrowCell::new(SifRpcClientState {
                    cd: SifRpcClientData {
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
                    epoch: u32::MAX,
                }),
            }
        }

        /// Binds once to `server_id` and records the current `iop_reboot_count()` epoch.
        pub fn bind_once(&self, server_id: u32) -> Result<bool, SifError> {
            let epoch = iop_reboot_count();
            self.inner.with(|st| {
                let cd_uc = to_uncached_addr((&raw mut st.cd) as usize) as *mut SifRpcClientData;
                let ok = sif_bind_rpc(cd_uc, server_id)?;
                if ok {
                    st.epoch = epoch;
                }
                Ok(ok)
            })
        }

        /// Returns `true` if bound for the current IOP reboot epoch.
        pub fn is_bound(&self) -> bool {
            let epoch = iop_reboot_count();
            self.inner.with(|st| {
                let cd_uc = to_uncached_addr((&raw const st.cd) as usize) as *const SifRpcClientData;
                st.epoch == epoch && unsafe { read_volatile(&(*cd_uc).server) != 0 }
            })
        }

        /// Ensures this client is bound for the current IOP epoch, retrying up to `retries` times.
        pub fn ensure_bound(&self, server_id: u32, retries: u32) -> Result<bool, SifError> {
            if self.is_bound() {
                return Ok(true);
            }
            sif_init_rpc()?;
            for _ in 0..retries {
                if self.bind_once(server_id)? {
                    return Ok(true);
                }
                spin_nop();
            }
            Ok(false)
        }

        /// Calls an already-bound RPC using uncached/already-coherent DMA buffers.
        pub fn call_bound_uncached(
            &self,
            fn_id: i32,
            send_phys: u32,
            send_size: usize,
            recv_phys: u32,
            recv_size: usize,
        ) -> Result<(), SifError> {
            self.inner.with(|st| {
                let cd_uc = to_uncached_addr((&raw const st.cd) as usize) as *const SifRpcClientData;
                sif_call_rpc_uncached(cd_uc, fn_id, send_phys, send_size, recv_phys, recv_size)
            })
        }

        /// Calls an RPC with a custom bind retry budget, verifying current IOP epoch first.
        pub fn call_uncached_retries(
            &self,
            server_id: u32,
            retries: u32,
            fn_id: i32,
            send_phys: u32,
            send_size: usize,
            recv_phys: u32,
            recv_size: usize,
        ) -> Result<(), SifError> {
            if !self.ensure_bound(server_id, retries)? {
                return Err(SifError::IopNotReady);
            }
            self.call_bound_uncached(fn_id, send_phys, send_size, recv_phys, recv_size)
        }

        /// Calls an RPC using uncached/already-coherent DMA buffers, verifying current IOP epoch first.
        pub fn call_uncached(
            &self,
            server_id: u32,
            fn_id: i32,
            send_phys: u32,
            send_size: usize,
            recv_phys: u32,
            recv_size: usize,
        ) -> Result<(), SifError> {
            self.call_uncached_retries(
                server_id,
                64,
                fn_id,
                send_phys,
                send_size,
                recv_phys,
                recv_size,
            )
        }
    }

    impl RpcSemaGuard {
        fn acquire() -> Result<Self, SifError> {
            let claimed_id: Option<i32> = without_interrupts(|| {
                let busy_uc = to_uncached_addr(SYNC_SEMA_BUSY.get() as usize) as *mut bool;
                let sema_uc = to_uncached_addr(SYNC_RPC_SEMA.get() as usize) as *mut i32;
                if unsafe { read_volatile(busy_uc) } {
                    return None;
                }
                unsafe { write_volatile(busy_uc, true) };
                Some(unsafe { read_volatile(sema_uc) })
            });

            if let Some(mut id) = claimed_id {
                if id < 0 {
                    let mut attr = EeSemaAttr {
                        max_count: 1,
                        init_count: 0,
                        ..Default::default()
                    };
                    id = create_sema(&mut attr);
                    if id < 0 {
                        without_interrupts(|| {
                            let busy_uc = to_uncached_addr(SYNC_SEMA_BUSY.get() as usize) as *mut bool;
                            unsafe { write_volatile(busy_uc, false) };
                        });
                        return Err(SifError::SemaphoreFailed);
                    }
                    let sema_uc = to_uncached_addr(SYNC_RPC_SEMA.get() as usize) as *mut i32;
                    unsafe { write_volatile(sema_uc, id) };
                }
                return Ok(Self {
                    id,
                    ephemeral: false,
                });
            }
            let mut attr = EeSemaAttr {
                max_count: 1,
                init_count: 0,
                ..Default::default()
            };
            let id = create_sema(&mut attr);
            if id < 0 {
                return Err(SifError::SemaphoreFailed);
            }
            Ok(Self {
                id,
                ephemeral: true,
            })
        }
    }

    impl Drop for RpcSemaGuard {
        fn drop(&mut self) {
            if self.ephemeral {
                let _ = delete_sema(self.id);
            } else {
                without_interrupts(|| {
                    let busy_uc = to_uncached_addr(SYNC_SEMA_BUSY.get() as usize) as *mut bool;
                    unsafe { write_volatile(busy_uc, false) };
                });
            }
        }
    }

    /// Fetches arbitrary bytes from IOP memory via `SIF_CMD_RPC_RDATA` (`sceSifGetOtherData`).
    pub fn sif_get_other_data(src_iop_addr: u32, dest_ee: &mut [u8]) -> Result<(), SifError> {
        const SIF_CMD_RPC_RDATA: u32 = 0x8000_000C;

        #[repr(C)]
        struct SifRpcOtherDataPkt {
            hdr: SifCmdHeader,
            rec_id: i32,
            pkt_addr: u32,
            rpc_id: i32,
            recvbuf: u32,
            src: u32,
            dest: u32,
            size: i32,
        }

        if dest_ee.is_empty() {
            return Ok(());
        }
        sif_init_rpc()?;

        // Bounce through a 64-byte-aligned uncached static so IOP DMA never touches unaligned
        // or cached stack memory and D-cache writebacks can never clobber `rdata.sema_id`.
        let rdata_uc = to_uncached_addr(RDATA_HDR.get() as usize) as *mut SifRpcHeader;
        let bounce_ptr = RDATA_BOUNCE.get() as *mut u8;
        let bounce_uc = to_uncached_addr(bounce_ptr as usize) as *const u8;
        let bounce_phys = to_dma_phys_addr(bounce_ptr as usize);

        let mut offset = 0usize;
        while offset < dest_ee.len() {
            let cur_src = src_iop_addr.wrapping_add(offset as u32);
            let aligned_src = cur_src & !3;
            let lead = (cur_src & 3) as usize;
            let chunk = (dest_ee.len() - offset).min(256 - lead);
            let dma_size = (lead + chunk + 15) & !15;
            let pkt = alloc_rpc_packet().ok_or(SifError::PacketExhausted)?;
            let rpc_id = unsafe { read_volatile(&(*pkt).rpc_id) as u32 };

            let sema = match RpcSemaGuard::acquire() {
                Ok(s) => s,
                Err(err) => {
                    free_rpc_packet(pkt);
                    return Err(err);
                }
            };

            unsafe {
                write_volatile(&mut (*rdata_uc).pkt_addr, pkt as u32);
                write_volatile(&mut (*rdata_uc).rpc_id, rpc_id);
                write_volatile(&mut (*rdata_uc).sema_id, sema.id);
                write_volatile(&mut (*rdata_uc).mode, 0);
            }

            let other_uc = pkt as *mut SifRpcOtherDataPkt;
            unsafe {
                write_volatile(&mut (*other_uc).recvbuf, rdata_uc as u32);
                write_volatile(&mut (*other_uc).src, aligned_src);
                write_volatile(&mut (*other_uc).dest, bounce_phys);
                write_volatile(&mut (*other_uc).size, dma_size as i32);
            }

            if let Err(err) = send_sif_cmd_uncached(
                SIF_CMD_RPC_RDATA,
                0,
                pkt as *mut u8,
                RPC_PACKET_SIZE,
                0,
                0,
                0,
            ) {
                free_rpc_packet(pkt);
                return Err(err);
            }

            let _ = wait_sema(sema.id);
            drop(sema);

            for (i, dst) in dest_ee[offset..offset + chunk].iter_mut().enumerate() {
                *dst = unsafe { read_volatile(bounce_uc.add(lead + i)) };
            }
            offset += chunk;
        }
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

        let sema = match RpcSemaGuard::acquire() {
            Ok(s) => s,
            Err(err) => {
                free_rpc_packet(pkt);
                return Err(err);
            }
        };

        unsafe {
            write_volatile(&mut (*cd_uc).command, 0);
            write_volatile(&mut (*cd_uc).server, 0);
            write_volatile(&mut (*cd_uc).buf, 0);
            write_volatile(&mut (*cd_uc).cbuf, 0);
            write_volatile(&mut (*cd_uc).hdr.pkt_addr, pkt as u32);
            write_volatile(&mut (*cd_uc).hdr.rpc_id, rpc_id);
            write_volatile(&mut (*cd_uc).hdr.sema_id, sema.id);
            write_volatile(&mut (*bind_uc).cd, cd_uc as u32);
            write_volatile(&mut (*bind_uc).sid, sid);
        }

        if let Err(err) = send_sif_cmd(
            SIF_CMD_RPC_BIND,
            0,
            pkt as *mut u8,
            RPC_PACKET_SIZE,
            0,
            0,
            0,
        ) {
            unsafe {
                write_volatile(&mut (*cd_uc).hdr.pkt_addr, 0);
                write_volatile(&mut (*cd_uc).hdr.sema_id, -1);
            }
            free_rpc_packet(pkt);
            return Err(err);
        }

        let _ = wait_sema(sema.id);
        drop(sema);
        Ok(unsafe { read_volatile(&(*cd_uc).server) } != 0)
    }

    fn sif_call_rpc_inner(
        cd: *const SifRpcClientData,
        rpc_number: i32,
        send_buf_phys: u32,
        send_size: usize,
        recv_buf_phys: u32,
        recv_size: usize,
        flush_dcache: bool,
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

        let sema = match RpcSemaGuard::acquire() {
            Ok(s) => s,
            Err(err) => {
                free_rpc_packet(pkt);
                return Err(err);
            }
        };

        unsafe {
            write_volatile(&mut (*cd_uc).hdr.pkt_addr, pkt as u32);
            write_volatile(&mut (*cd_uc).hdr.rpc_id, rpc_id);
            write_volatile(&mut (*cd_uc).hdr.sema_id, sema.id);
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

        let send_res = if flush_dcache {
            send_sif_cmd(
                SIF_CMD_RPC_CALL,
                0,
                pkt as *mut u8,
                RPC_PACKET_SIZE,
                send_buf_phys,
                iop_buf,
                send_size,
            )
        } else {
            send_sif_cmd_uncached(
                SIF_CMD_RPC_CALL,
                0,
                pkt as *mut u8,
                RPC_PACKET_SIZE,
                send_buf_phys,
                iop_buf,
                send_size,
            )
        };
        if let Err(err) = send_res {
            unsafe {
                write_volatile(&mut (*cd_uc).hdr.pkt_addr, 0);
                write_volatile(&mut (*cd_uc).hdr.sema_id, -1);
            }
            free_rpc_packet(pkt);
            return Err(err);
        }

        let _ = wait_sema(sema.id);
        drop(sema);
        if flush_dcache {
            flush_cache(CacheOp::WritebackDcache);
        }
        Ok(())
    }

    /// Calls a bound IOP SIFRPC function synchronously (`sceSifCallRpc`), flushing EE D-cache.
    pub fn sif_call_rpc(
        cd: *const SifRpcClientData,
        rpc_number: i32,
        send_buf_phys: u32,
        send_size: usize,
        recv_buf_phys: u32,
        recv_size: usize,
    ) -> Result<(), SifError> {
        sif_call_rpc_inner(
            cd,
            rpc_number,
            send_buf_phys,
            send_size,
            recv_buf_phys,
            recv_size,
            true,
        )
    }

    /// Calls a bound IOP SIFRPC function synchronously when both `send_buf` and `recv_buf` are
    /// accessed solely through uncached (`0x2000_0000`) or UCAB (`0x3000_0000` + `sync.l`) aliases,
    /// eliminating two redundant full-D-cache writeback syscalls per RPC.
    pub fn sif_call_rpc_uncached(
        cd: *const SifRpcClientData,
        rpc_number: i32,
        send_buf_phys: u32,
        send_size: usize,
        recv_buf_phys: u32,
        recv_size: usize,
    ) -> Result<(), SifError> {
        sif_call_rpc_inner(
            cd,
            rpc_number,
            send_buf_phys,
            send_size,
            recv_buf_phys,
            recv_size,
            false,
        )
    }

    /// Loads and starts an IOP IRX module (e.g. `rom0:XSIO2MAN`, `rom0:XPADMAN`) via `LOADFILE`.
    pub fn sif_load_module(path: &str, args: &str) -> Result<LoadModuleResult, SifError> {
        if !LOADFILE_CLIENT.ensure_bound(SifServerId::LoadFile as u32, 32)? {
            return Err(SifError::BindTimeout);
        }

        let payload = build_loadfile_module_arg(path, args);
        LOADFILE_ARG.with_uncached(|arg_uc, arg_phys| {
            unsafe { write_volatile(arg_uc, payload) };
            LOADFILE_CLIENT.call_bound_uncached(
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
        })
    }
}
