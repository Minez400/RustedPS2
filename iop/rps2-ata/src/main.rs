#![no_std]
#![no_main]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

//! RustedPS2 Native ATA/IDE HDD Block Bridge (`rps2-ata.irx`).
//!
//! Pure-Rust `#![no_std]` Thin-IOP block driver built directly atop `rps2-dev9.irx`:
//! - Detects `speed::CAP_ATA` and probes master/slave HDDs via `IDENTIFY DEVICE`.
//! - Exposes bounded 4 KB (`8 * 512` B) LBA28/LBA48 sector read/write, cache flush,
//!   and standby over SIF RPC (`service_id::ATA_BLOCK_BRIDGE = 0x5250_0003`).

mod ata_hw;

use core::ffi::c_void;
use core::mem::size_of;
use core::panic::PanicInfo;
use core::ptr;

#[cfg(target_arch = "mips")]
use ps2_iop::hw::speed;
#[cfg(target_arch = "mips")]
use ps2_iop::kernel::{IopThreadParam, TH_ATTR_C};
use ps2_iop::ata_proto::{
    ata_op, AtaIdentifyReply, AtaSectorReply, AtaSectorReq, ATA_RPC_BUF_BYTES, ATA_SECTOR_BYTES,
};
use ps2_iop::kernel::{SifRpcQueueSlot, SifRpcServerSlot};
use ps2_iop::ring::{service_id, status, RPS2_PROTO_MAGIC};
use ps2_iop::sync::{DmaStatic, IopBorrowCell, SingleThread};
use ps2_iop::{version_bcd, ModuleStatus};

use crate::ata_hw::AtaDriver;

ps2_iop::iop_module!(b"rps2_ata\0", 1, 0);
ps2_iop::use_thbase!();
ps2_iop::use_sifcmd!();
ps2_iop::use_stdio!();
ps2_iop::use_rps2_dev9!();

#[repr(C, align(16))]
struct RpcBuf([u8; ATA_RPC_BUF_BYTES]);

static DRIVER: IopBorrowCell<AtaDriver> = IopBorrowCell::new(AtaDriver::new());
static RPC_BUF: DmaStatic<RpcBuf> = DmaStatic::new(RpcBuf([0; ATA_RPC_BUF_BYTES]));
static RPC_SERVER: DmaStatic<SifRpcServerSlot> = DmaStatic::new(SifRpcServerSlot::zeroed());
static RPC_QUEUE: DmaStatic<SifRpcQueueSlot> = DmaStatic::new(SifRpcQueueSlot::zeroed());

fn write_sector_reply(
    out: *mut u8,
    st: i32,
    sectors_done: u16,
    ata_status: u8,
    ata_error: u8,
    seq: u32,
) -> *mut c_void {
    let reply = AtaSectorReply {
        magic: RPS2_PROTO_MAGIC,
        status: st,
        sectors_done,
        ata_status,
        ata_error,
        seq,
        _reserved: [0; 4],
    };
    unsafe {
        ptr::write_unaligned(out.cast::<AtaSectorReply>(), reply);
    }
    out.cast()
}

extern "C" fn ata_rpc_dispatch(func_id: i32, data: *mut c_void, size: i32) -> *mut c_void {
    let out = RPC_BUF.as_ptr().cast::<u8>();
    let Some(mut drv) = DRIVER.try_borrow_mut::<SingleThread>() else {
        return write_sector_reply(out, status::ERR_BUSY, 0, 0, 0, 0);
    };
    if data.is_null() || size < 0 {
        return write_sector_reply(out, status::ERR_BAD_MAGIC, 0, drv.last_status, drv.last_error, 0);
    }
    let rx_size = (size as usize).min(ATA_RPC_BUF_BYTES);
    let hdr_sz = size_of::<AtaSectorReq>();

    match func_id {
        ata_op::IDENTIFY => {
            let drive = if rx_size >= hdr_sz {
                let req = unsafe { ptr::read_unaligned(data.cast::<AtaSectorReq>()) };
                if req.magic != RPS2_PROTO_MAGIC {
                    return write_sector_reply(
                        out,
                        status::ERR_BAD_MAGIC,
                        0,
                        drv.last_status,
                        drv.last_error,
                        req.seq,
                    );
                }
                req.drive & 1
            } else {
                0
            };
            let speed_rev = drv.speed_rev;
            let st = match drv.identify(drive, speed_rev) {
                Ok(()) => status::OK,
                Err(code) => code,
            };
            let d = *drv.drive(drive);
            let reply = AtaIdentifyReply {
                magic: RPS2_PROTO_MAGIC,
                status: st,
                flags: d.flags,
                driver_version_bcd: version_bcd(1, 0),
                speed_rev: drv.speed_rev,
                total_sectors: d.total_sectors,
                read_ops: drv.read_ops,
                write_ops: drv.write_ops,
                model: d.model,
                raw_status: drv.last_raw_status,
                ata_error: drv.last_error,
                probe_stage: drv.probe_stage,
                _pad: [0; 4],
            };
            unsafe {
                ptr::write_unaligned(out.cast::<AtaIdentifyReply>(), reply);
            }
            out.cast()
        }
        ata_op::READ_SECTORS => {
            if rx_size < hdr_sz {
                return write_sector_reply(
                    out,
                    status::ERR_BAD_MAGIC,
                    0,
                    drv.last_status,
                    drv.last_error,
                    0,
                );
            }
            let req = unsafe { ptr::read_unaligned(data.cast::<AtaSectorReq>()) };
            if req.magic != RPS2_PROTO_MAGIC {
                return write_sector_reply(
                    out,
                    status::ERR_BAD_MAGIC,
                    0,
                    drv.last_status,
                    drv.last_error,
                    req.seq,
                );
            }
            let payload_dst = unsafe {
                core::slice::from_raw_parts_mut(out.add(hdr_sz), ATA_RPC_BUF_BYTES - hdr_sz)
            };
            match drv.read_sectors(req.drive & 1, req.lba, req.sector_count, payload_dst) {
                Ok(done) => write_sector_reply(
                    out,
                    status::OK,
                    done,
                    drv.last_status,
                    drv.last_error,
                    req.seq,
                ),
                Err(code) => write_sector_reply(
                    out,
                    code,
                    0,
                    drv.last_status,
                    drv.last_error,
                    req.seq,
                ),
            }
        }
        ata_op::WRITE_SECTORS => {
            if rx_size < hdr_sz {
                return write_sector_reply(
                    out,
                    status::ERR_BAD_MAGIC,
                    0,
                    drv.last_status,
                    drv.last_error,
                    0,
                );
            }
            let req = unsafe { ptr::read_unaligned(data.cast::<AtaSectorReq>()) };
            let need = usize::from(req.sector_count) * ATA_SECTOR_BYTES;
            if req.magic != RPS2_PROTO_MAGIC {
                return write_sector_reply(
                    out,
                    status::ERR_BAD_MAGIC,
                    0,
                    drv.last_status,
                    drv.last_error,
                    req.seq,
                );
            }
            if hdr_sz + need > rx_size {
                return write_sector_reply(
                    out,
                    status::ERR_TOO_LARGE,
                    0,
                    drv.last_status,
                    drv.last_error,
                    req.seq,
                );
            }
            let payload_src =
                unsafe { core::slice::from_raw_parts(data.cast::<u8>().add(hdr_sz), need) };
            match drv.write_sectors(req.drive & 1, req.lba, req.sector_count, payload_src) {
                Ok(done) => write_sector_reply(
                    out,
                    status::OK,
                    done,
                    drv.last_status,
                    drv.last_error,
                    req.seq,
                ),
                Err(code) => write_sector_reply(
                    out,
                    code,
                    0,
                    drv.last_status,
                    drv.last_error,
                    req.seq,
                ),
            }
        }
        ata_op::FLUSH_CACHE => {
            let (drive, seq) = if rx_size >= hdr_sz {
                let req = unsafe { ptr::read_unaligned(data.cast::<AtaSectorReq>()) };
                if req.magic != RPS2_PROTO_MAGIC {
                    return write_sector_reply(
                        out,
                        status::ERR_BAD_MAGIC,
                        0,
                        drv.last_status,
                        drv.last_error,
                        req.seq,
                    );
                }
                (req.drive & 1, req.seq)
            } else {
                (0, 0)
            };
            let st = match drv.flush_cache(drive) {
                Ok(()) => status::OK,
                Err(code) => code,
            };
            write_sector_reply(out, st, 0, drv.last_status, drv.last_error, seq)
        }
        ata_op::STANDBY => {
            let (drive, seq) = if rx_size >= hdr_sz {
                let req = unsafe { ptr::read_unaligned(data.cast::<AtaSectorReq>()) };
                if req.magic != RPS2_PROTO_MAGIC {
                    return write_sector_reply(
                        out,
                        status::ERR_BAD_MAGIC,
                        0,
                        drv.last_status,
                        drv.last_error,
                        req.seq,
                    );
                }
                (req.drive & 1, req.seq)
            } else {
                (0, 0)
            };
            let st = match drv.standby(drive) {
                Ok(()) => status::OK,
                Err(code) => code,
            };
            write_sector_reply(out, st, 0, drv.last_status, drv.last_error, seq)
        }
        _ => write_sector_reply(out, status::ERR_BAD_OP, 0, drv.last_status, drv.last_error, 0),
    }
}

extern "C" fn ata_rpc_thread(_arg: *mut c_void) {
    #[cfg(target_arch = "mips")]
    unsafe {
        sifcmd::sif_init_rpc(0);
        let q = (*RPC_QUEUE.as_ptr()).as_mut_ptr();
        let srv = (*RPC_SERVER.as_ptr()).as_mut_ptr();
        let buf = RPC_BUF.as_ptr().cast::<c_void>();
        let tid = thbase::get_thread_id();
        sifcmd::sif_set_rpc_queue(q, tid);
        sifcmd::sif_register_rpc(
            srv,
            service_id::ATA_BLOCK_BRIDGE,
            ata_rpc_dispatch,
            buf,
            ptr::null_mut(),
            ptr::null_mut(),
            q,
        );
        sifcmd::sif_rpc_loop(q);
    }
}

#[no_mangle]
#[link_section = ".text.startup"]
pub extern "C" fn _start(_argc: i32, _argv: *const *const u8) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        let rev = rps2dev9::get_hw_rev();
        let caps = rps2dev9::get_caps();
        if (caps & speed::CAP_ATA) == 0 {
            let _ = stdio::iop_printf(
                c"[rps2_ata] ATA capability absent (caps=0x%04X)\n".as_ptr().cast(),
                u32::from(caps),
            );
            return ModuleStatus::NoResident.as_raw();
        }

        let (present, lba48) = DRIVER
            .try_with::<SingleThread, _>(|drv| {
                let _ = drv.identify(0, rev);
                let d0 = *drv.drive(0);
                (d0.present, d0.lba48)
            })
            .unwrap_or((false, false));

        let param = IopThreadParam {
            attr: TH_ATTR_C,
            option: 0,
            entry: ata_rpc_thread,
            stack_size: 0x1000,
            priority: 0x22,
        };
        let tid = thbase::create_thread(&param);
        if tid <= 0 || thbase::start_thread(tid, ptr::null_mut()) != 0 {
            if tid > 0 {
                let _ = thbase::delete_thread(tid);
            }
            return ModuleStatus::NoResident.as_raw();
        }

        let _ = stdio::iop_printf(
            c"[rps2_ata] resident v1.00 (sid=0x%08X present=%u lba48=%u)\n"
                .as_ptr()
                .cast(),
            service_id::ATA_BLOCK_BRIDGE,
            u32::from(present),
            u32::from(lba48),
        );
    }
    ModuleStatus::Resident.as_raw()
}

#[panic_handler]
fn panic_halt(_info: &PanicInfo<'_>) -> ! {
    loop {
        ps2_iop::hw::delay_nops(16);
    }
}
