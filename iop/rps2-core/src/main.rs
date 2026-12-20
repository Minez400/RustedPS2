#![no_std]
#![no_main]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

//! RustedPS2 Core Bridge IOP Module (`rps2_core.irx`).
//!
//! Pure-Rust `#![no_std]` resident driver for the PlayStation 2 IOP (MIPS R3000A):
//! - Exports resident library `rps2core` (v1.00) via `loadcore`.
//! - Runs a dedicated SIF RPC server thread on Service ID `0x5250_0001`.
//! - Serves live IOP RAM/clock telemetry and bounded 4 KB FNV-1a burst echo tests.

use core::ffi::c_void;
use core::mem::size_of;
use core::panic::PanicInfo;
use core::ptr;

use ps2_iop::abi::IopExportTable;
use ps2_iop::kernel::{IopSysClock, IopThreadParam, SifRpcQueueSlot, SifRpcServerSlot, TH_ATTR_C};
use ps2_iop::ring::{
    core_op, fnv1a_32, service_id, status, CoreInfoReply, Rps2PacketHeader, RPS2_PROTO_MAGIC,
    RPS2_PROTO_VERSION,
};
use ps2_iop::sync::{DmaStatic, IrqCell};
use ps2_iop::{version_bcd, ModuleStatus};

ps2_iop::iop_module!(b"rps2_core\0", 1, 0);
ps2_iop::use_loadcore!();
ps2_iop::use_intrman!();
ps2_iop::use_sysmem!();
ps2_iop::use_thbase!();
ps2_iop::use_sifcmd!();
ps2_iop::use_stdio!();

const RPC_BUF_BYTES: usize = 4096;
const MAX_ECHO_PAYLOAD: usize = RPC_BUF_BYTES - size_of::<Rps2PacketHeader>();

#[repr(C, align(16))]
struct RpcBuf([u8; RPC_BUF_BYTES]);

static RPC_QUEUE: DmaStatic<SifRpcQueueSlot> = DmaStatic::new(SifRpcQueueSlot::zeroed());
static RPC_SERVER: DmaStatic<SifRpcServerSlot> = DmaStatic::new(SifRpcServerSlot::zeroed());
static RPC_BUF: DmaStatic<RpcBuf> = DmaStatic::new(RpcBuf([0; RPC_BUF_BYTES]));
static HANDLED_REQUESTS: IrqCell<u32> = IrqCell::new(0);

extern "C" fn export_noop() -> i32 {
    0
}

extern "C" fn export_handled_count() -> u32 {
    HANDLED_REQUESTS.get::<intrman::IrqCtrl>()
}

extern "C" fn export_max_burst() -> u32 {
    MAX_ECHO_PAYLOAD as u32
}

#[used]
#[link_section = ".iop.export.rps2core"]
static RPS2_CORE_EXPORTS: IopExportTable<6> = IopExportTable::new(
    "rps2core",
    version_bcd(1, 0),
    [
        export_noop as *const (),          // 0: start placeholder
        export_noop as *const (),          // 1: reserved
        export_noop as *const (),          // 2: stop placeholder
        export_noop as *const (),          // 3: reserved
        export_handled_count as *const (), // 4: query handled RPC count
        export_max_burst as *const (),     // 5: query max burst payload bytes
    ],
);

extern "C" fn rpc_dispatch(func_id: i32, data: *mut c_void, size: i32) -> *mut c_void {
    HANDLED_REQUESTS.with::<intrman::IrqCtrl, _>(|n| *n = n.wrapping_add(1));
    let out_buf = RPC_BUF.as_ptr().cast::<u8>();

    match func_id {
        core_op::QUERY_INFO => {
            #[cfg(target_arch = "mips")]
            let (total, free, max_blk, clk) = unsafe {
                let mut c = IopSysClock::default();
                thbase::get_system_time(&mut c);
                (
                    sysmem::query_mem_size(),
                    sysmem::query_total_free_mem_size(),
                    sysmem::query_max_free_mem_size(),
                    c,
                )
            };
            #[cfg(not(target_arch = "mips"))]
            let (total, free, max_blk, clk) =
                (2 * 1024 * 1024, 1024 * 1024, 512 * 1024, IopSysClock::default());

            let reply = CoreInfoReply {
                magic: RPS2_PROTO_MAGIC,
                proto_version: RPS2_PROTO_VERSION,
                driver_version_bcd: version_bcd(1, 0),
                total_iop_ram: total,
                free_iop_ram: free,
                max_free_block: max_blk,
                max_burst_bytes: MAX_ECHO_PAYLOAD as u32,
                sys_clock_lo: clk.lo,
                sys_clock_hi: clk.hi,
            };
            unsafe {
                ptr::write(out_buf.cast::<CoreInfoReply>(), reply);
            }
            out_buf.cast()
        }
        core_op::ECHO_BURST => {
            let hdr_sz = size_of::<Rps2PacketHeader>();
            if data.is_null() || size < hdr_sz as i32 || (size as usize) > RPC_BUF_BYTES {
                let mut err_hdr = Rps2PacketHeader::new(0, 0);
                err_hdr.status = status::ERR_TOO_LARGE;
                unsafe {
                    ptr::write(out_buf.cast::<Rps2PacketHeader>(), err_hdr);
                }
                return out_buf.cast();
            }
            let hdr_ptr = data.cast::<Rps2PacketHeader>();
            let mut hdr = unsafe { ptr::read_unaligned(hdr_ptr) };
            if !hdr.is_valid() {
                hdr.status = status::ERR_BAD_MAGIC;
                hdr.payload_len = 0;
            } else {
                let plen = (hdr.payload_len as usize).min(MAX_ECHO_PAYLOAD);
                let avail = (size as usize).saturating_sub(hdr_sz).min(plen);
                let payload = unsafe {
                    core::slice::from_raw_parts(data.cast::<u8>().add(hdr_sz), avail)
                };
                hdr.checksum = fnv1a_32(payload);
                hdr.payload_len = avail as u32;
                hdr.status = status::OK;
            }
            unsafe {
                ptr::write_unaligned(hdr_ptr, hdr);
            }
            data
        }
        _ => {
            let mut err_hdr = Rps2PacketHeader::new(0, 0);
            err_hdr.status = status::ERR_BAD_OP;
            unsafe {
                ptr::write(out_buf.cast::<Rps2PacketHeader>(), err_hdr);
            }
            out_buf.cast()
        }
    }
}

extern "C" fn rpc_server_thread(_arg: *mut c_void) {
    #[cfg(target_arch = "mips")]
    unsafe {
        let thid = thbase::get_thread_id();
        let q = (*RPC_QUEUE.as_ptr()).as_mut_ptr();
        let srv = (*RPC_SERVER.as_ptr()).as_mut_ptr();
        let buf = RPC_BUF.as_ptr().cast::<c_void>();
        sifcmd::sif_init_rpc(0);
        sifcmd::sif_set_rpc_queue(q, thid);
        sifcmd::sif_register_rpc(
            srv,
            service_id::CORE_BRIDGE,
            rpc_dispatch,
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
        if loadcore::register_library_entries(RPS2_CORE_EXPORTS.as_ptr()) != 0 {
            return ModuleStatus::NoResident.as_raw();
        }
        let param = IopThreadParam {
            attr: TH_ATTR_C,
            option: 0,
            entry: rpc_server_thread,
            stack_size: 2048,
            priority: 0x20,
        };
        let thid = thbase::create_thread(&param);
        if thid <= 0 {
            let _ = loadcore::release_library_entries(RPS2_CORE_EXPORTS.as_ptr());
            return ModuleStatus::NoResident.as_raw();
        }
        if thbase::start_thread(thid, ptr::null_mut()) != 0 {
            let _ = thbase::delete_thread(thid);
            let _ = loadcore::release_library_entries(RPS2_CORE_EXPORTS.as_ptr());
            return ModuleStatus::NoResident.as_raw();
        }
        let _ = stdio::iop_printf(
            c"[rps2_core] resident v1.00 (sid=0x%08X, burst=%u B)\n".as_ptr().cast(),
            service_id::CORE_BRIDGE,
            MAX_ECHO_PAYLOAD as u32,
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
