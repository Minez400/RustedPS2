#![no_std]
#![no_main]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

//! RustedPS2 Native USB 1.1 OHCI Host Controller Bridge (`rps2-usb.irx`).
//!
//! Pure-Rust `#![no_std]` Thin-IOP USB host controller driver for PlayStation 2:
//! - Initializes the IOP OHCI 1.0a controller (`0xBF80_1600`) and registers IRQ 22.
//! - Uses interrupt-driven `WDH`/`SF` semaphore wakeup and OHCI 1.0a §5.2.7.1.2 safe ED unlinking.
//! - Keeps 256-byte aligned HCCA + 16-byte aligned ED/TD + 2 KB DMA buffer in `.bss`.
//! - Exposes root hub status/reset and synchronous Control/Bulk transfers over SIF RPC
//!   (`service_id::USB_HOST_BRIDGE = 0x5250_0004`).

mod ohci_hw;

use core::ffi::c_void;
use core::mem::size_of;
use core::panic::PanicInfo;
use core::ptr;

#[cfg(target_arch = "mips")]
use ps2_iop::hw::irq;
#[cfg(target_arch = "mips")]
use ps2_iop::kernel::{IopSemaParam, IopThreadParam, SEMA_ATTR_FIFO, TH_ATTR_C};
use ps2_iop::kernel::{SifRpcQueueSlot, SifRpcServerSlot};
use ps2_iop::ring::{service_id, status, RPS2_PROTO_MAGIC};
use ps2_iop::sync::{DmaStatic, IopBorrowCell};
use ps2_iop::usb_proto::{
    usb_flags, usb_op, UsbBulkReq, UsbControlReq, UsbInfoReply, UsbPortReq, UsbXferReply,
    USB_RPC_BUF_BYTES,
};
use ps2_iop::{version_bcd, ModuleStatus};

#[cfg(target_arch = "mips")]
use crate::ohci_hw::{handle_ohci_irq, OHCI_IRQ};
use crate::ohci_hw::{OhciDmaPool, OhciDriver, UsbIoBuf};

ps2_iop::iop_module!(b"rps2_usb\0", 1, 0);
ps2_iop::use_loadcore!();
ps2_iop::use_intrman!();
ps2_iop::use_thbase!();
ps2_iop::use_thsemap!();
ps2_iop::use_sifcmd!();
ps2_iop::use_stdio!();

#[repr(C, align(16))]
struct RpcBuf([u8; USB_RPC_BUF_BYTES]);

static DRIVER: IopBorrowCell<OhciDriver> = IopBorrowCell::new(OhciDriver::new());
static DMA_POOL: DmaStatic<OhciDmaPool> = DmaStatic::new(OhciDmaPool::zeroed());
static RPC_BUF: DmaStatic<RpcBuf> = DmaStatic::new(RpcBuf([0; USB_RPC_BUF_BYTES]));
static RPC_SERVER: DmaStatic<SifRpcServerSlot> = DmaStatic::new(SifRpcServerSlot::zeroed());
static RPC_QUEUE: DmaStatic<SifRpcQueueSlot> = DmaStatic::new(SifRpcQueueSlot::zeroed());

#[cfg(target_arch = "mips")]
extern "C" fn ohci_irq_handler(_arg: *mut c_void) -> i32 {
    handle_ohci_irq();
    1
}

fn write_xfer_reply(out: *mut u8, st: i32, actual_len: u16, cc: u8, next_toggle: u8) -> *mut c_void {
    let reply = UsbXferReply {
        magic: RPS2_PROTO_MAGIC,
        status: st,
        actual_len,
        cc,
        next_toggle,
        _reserved: [0; 5],
    };
    unsafe {
        ptr::write_unaligned(out.cast::<UsbXferReply>(), reply);
    }
    out.cast()
}

extern "C" fn usb_rpc_dispatch(func_id: i32, data: *mut c_void, size: i32) -> *mut c_void {
    let out = RPC_BUF.as_ptr().cast::<u8>();
    let Some(mut drv) = DRIVER.try_borrow_mut::<intrman::IrqCtrl>() else {
        return write_xfer_reply(out, status::ERR_BUSY, 0, 0xF, 0);
    };
    let pool = unsafe { &mut *DMA_POOL.as_ptr() };
    if data.is_null() || size < 0 {
        return write_xfer_reply(out, status::ERR_BAD_MAGIC, 0, 0xF, 0);
    }
    let rx_size = (size as usize).min(USB_RPC_BUF_BYTES);

    match func_id {
        usb_op::QUERY_INFO => {
            let reply = UsbInfoReply {
                magic: RPS2_PROTO_MAGIC,
                status: if drv.ready { status::OK } else { status::ERR_HARDWARE },
                driver_version_bcd: version_bcd(1, 0),
                num_ports: drv.num_ports,
                hc_revision: drv.hc_revision,
                hc_control: drv.read_control(),
                port_status: [drv.read_port_status(0), drv.read_port_status(1)],
                irq_count: drv.irq_count(),
                xfer_count: drv.xfer_count,
                _reserved: [0; 2],
            };
            unsafe {
                ptr::write_unaligned(out.cast::<UsbInfoReply>(), reply);
            }
            out.cast()
        }
        usb_op::PORT_RESET => {
            if rx_size < size_of::<UsbPortReq>() {
                return write_xfer_reply(out, status::ERR_BAD_MAGIC, 0, 0xF, 0);
            }
            let req = unsafe { ptr::read_unaligned(data.cast::<UsbPortReq>()) };
            if req.magic != RPS2_PROTO_MAGIC {
                return write_xfer_reply(out, status::ERR_BAD_MAGIC, 0, 0xF, 0);
            }
            match drv.port_reset(req.port as usize) {
                Ok(port_st) => write_xfer_reply(out, status::OK, (port_st & 0xFFFF) as u16, 0, 0),
                Err(code) => write_xfer_reply(out, code, 0, 0xF, 0),
            }
        }
        usb_op::CONTROL_XFER => {
            let hdr_sz = size_of::<UsbControlReq>();
            if rx_size < hdr_sz {
                return write_xfer_reply(out, status::ERR_BAD_MAGIC, 0, 0xF, 0);
            }
            let req = unsafe { ptr::read_unaligned(data.cast::<UsbControlReq>()) };
            if req.magic != RPS2_PROTO_MAGIC {
                return write_xfer_reply(out, status::ERR_BAD_MAGIC, 0, 0xF, 0);
            }
            let dir_in = (req.flags & usb_flags::DIR_IN) != 0;
            let data_len = usize::from(req.data_len);
            let io_buf = if dir_in {
                UsbIoBuf::In(unsafe {
                    core::slice::from_raw_parts_mut(out.add(hdr_sz), USB_RPC_BUF_BYTES - hdr_sz)
                })
            } else {
                if hdr_sz + data_len > rx_size {
                    return write_xfer_reply(out, status::ERR_TOO_LARGE, 0, 0xF, 0);
                }
                UsbIoBuf::Out(unsafe {
                    core::slice::from_raw_parts(data.cast::<u8>().add(hdr_sz), data_len)
                })
            };
            match drv.control_xfer(pool, &req, io_buf) {
                Ok((actual, cc)) => write_xfer_reply(
                    out,
                    if cc == 0 { status::OK } else { status::ERR_HARDWARE },
                    actual,
                    cc,
                    0,
                ),
                Err(code) => write_xfer_reply(out, code, 0, 0xF, 0),
            }
        }
        usb_op::BULK_XFER => {
            let hdr_sz = size_of::<UsbBulkReq>();
            if rx_size < hdr_sz {
                return write_xfer_reply(out, status::ERR_BAD_MAGIC, 0, 0xF, 0);
            }
            let req = unsafe { ptr::read_unaligned(data.cast::<UsbBulkReq>()) };
            if req.magic != RPS2_PROTO_MAGIC {
                return write_xfer_reply(out, status::ERR_BAD_MAGIC, 0, 0xF, 0);
            }
            let dir_in = (req.flags & usb_flags::DIR_IN) != 0;
            let data_len = usize::from(req.data_len);
            let io_buf = if dir_in {
                UsbIoBuf::In(unsafe {
                    core::slice::from_raw_parts_mut(out.add(hdr_sz), USB_RPC_BUF_BYTES - hdr_sz)
                })
            } else {
                if hdr_sz + data_len > rx_size {
                    return write_xfer_reply(out, status::ERR_TOO_LARGE, 0, 0xF, 0);
                }
                UsbIoBuf::Out(unsafe {
                    core::slice::from_raw_parts(data.cast::<u8>().add(hdr_sz), data_len)
                })
            };
            match drv.bulk_xfer(pool, &req, io_buf) {
                Ok((actual, cc, next_t)) => write_xfer_reply(
                    out,
                    if cc == 0 { status::OK } else { status::ERR_HARDWARE },
                    actual,
                    cc,
                    next_t,
                ),
                Err(code) => write_xfer_reply(out, code, 0, 0xF, 0),
            }
        }
        _ => write_xfer_reply(out, status::ERR_BAD_OP, 0, 0xF, 0),
    }
}

extern "C" fn usb_rpc_thread(_arg: *mut c_void) {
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
            service_id::USB_HOST_BRIDGE,
            usb_rpc_dispatch,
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
        let sema_param = IopSemaParam {
            attr: SEMA_ATTR_FIFO,
            option: 0,
            initial: 0,
            max: 1,
        };
        let xfer_sema = thsemap::create_sema(&sema_param);
        if xfer_sema < 0 {
            return ModuleStatus::NoResident.as_raw();
        }
        OHCI_IRQ.with::<intrman::IrqCtrl, _>(|st| st.xfer_sema = xfer_sema);

        let pool = &mut *DMA_POOL.as_ptr();
        let Some(mut drv) = DRIVER.try_borrow_mut::<intrman::IrqCtrl>() else {
            let _ = thsemap::delete_sema(xfer_sema);
            return ModuleStatus::NoResident.as_raw();
        };
        if !drv.prepare_hardware(pool) {
            let _ = thsemap::delete_sema(xfer_sema);
            let _ = stdio::iop_printf(c"[rps2_usb] OHCI controller absent\n".as_ptr().cast());
            return ModuleStatus::NoResident.as_raw();
        }
        if intrman::register_intr_handler(irq::USB_OHCI, 1, ohci_irq_handler, ptr::null_mut()) != 0 {
            let _ = thsemap::delete_sema(xfer_sema);
            return ModuleStatus::NoResident.as_raw();
        }
        let _ = intrman::enable_intr(irq::USB_OHCI);
        drv.enable_operational();
        let hc_rev = drv.hc_revision;
        let num_ports = drv.num_ports;
        drop(drv);

        let param = IopThreadParam {
            attr: TH_ATTR_C,
            option: 0,
            entry: usb_rpc_thread,
            stack_size: 0x1000,
            priority: 0x21,
        };
        let tid = thbase::create_thread(&param);
        if tid <= 0 || thbase::start_thread(tid, ptr::null_mut()) != 0 {
            if tid > 0 {
                let _ = thbase::delete_thread(tid);
            }
            if let Some(mut drv) = DRIVER.try_borrow_mut::<intrman::IrqCtrl>() {
                drv.stop_hardware();
            }
            let mut old = 0i32;
            let _ = intrman::disable_intr(irq::USB_OHCI, &mut old);
            let _ = intrman::release_intr_handler(irq::USB_OHCI);
            OHCI_IRQ.with::<intrman::IrqCtrl, _>(|st| st.xfer_sema = -1);
            let _ = thsemap::delete_sema(xfer_sema);
            return ModuleStatus::NoResident.as_raw();
        }

        let _ = stdio::iop_printf(
            c"[rps2_usb] resident v1.00 (sid=0x%08X ohci=0x%08X ports=%u)\n"
                .as_ptr()
                .cast(),
            service_id::USB_HOST_BRIDGE,
            hc_rev,
            u32::from(num_ports),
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
