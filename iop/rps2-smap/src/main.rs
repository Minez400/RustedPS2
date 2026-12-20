#![no_std]
#![no_main]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

//! RustedPS2 Native SMAP Ethernet Frame Bridge (`rps2-smap.irx`).
//!
//! Pure-Rust `#![no_std]` Thin-IOP Ethernet driver built directly atop `rps2-dev9.irx`:
//! - Reads factory MAC from SPEED 93C46 EEPROM via resident `rps2dev9` library.
//! - Registers SMAP interrupt bits on `rps2dev9`'s IRQ 13 multiplexer.
//! - Drives EMAC3 + MII PHY + TX/RX descriptor rings with zero heap allocation.
//! - Exposes raw Ethernet TX and 4-frame batch RX over SIF RPC (`0x5250_0002`) so the
//!   entire ARP/IPv4/DHCP/UDP/TCP/TLS stack executes at 294 MHz on the Emotion Engine.

mod emac3;
mod hw_smap;

use core::ffi::c_void;
use core::mem::size_of;
use core::panic::PanicInfo;
use core::ptr;

#[cfg(target_arch = "mips")]
use ps2_iop::hw::{smap, speed};
#[cfg(target_arch = "mips")]
use ps2_iop::kernel::{IopThreadParam, TH_ATTR_C};
use ps2_iop::kernel::{SifRpcQueueSlot, SifRpcServerSlot};
use ps2_iop::ring::{service_id, status, RPS2_PROTO_MAGIC};
use ps2_iop::smap_proto::{
    smap_op, SmapFrameHeader, SmapInfoReply, SmapRxBatchHeader, SmapTxReply,
    SMAP_MAX_ETH_FRAME, SMAP_RX_BATCH_BUF_BYTES, SMAP_RX_MAX_BATCH,
};
use ps2_iop::sync::{DmaStatic, IrqCell};
use ps2_iop::{version_bcd, ModuleStatus};

use crate::hw_smap::SmapDriver;

ps2_iop::iop_module!(b"rps2_smap\0", 1, 0);
ps2_iop::use_intrman!();
ps2_iop::use_thbase!();
ps2_iop::use_sifcmd!();
ps2_iop::use_stdio!();
ps2_iop::use_rps2_dev9!();

#[repr(C, align(16))]
struct RpcBuf([u8; SMAP_RX_BATCH_BUF_BYTES]);

static DRIVER: IrqCell<SmapDriver> = IrqCell::new(SmapDriver::new());
static RPC_BUF: DmaStatic<RpcBuf> = DmaStatic::new(RpcBuf([0; SMAP_RX_BATCH_BUF_BYTES]));
static RPC_SERVER: DmaStatic<SifRpcServerSlot> = DmaStatic::new(SifRpcServerSlot::zeroed());
static RPC_QUEUE: DmaStatic<SifRpcQueueSlot> = DmaStatic::new(SifRpcQueueSlot::zeroed());

#[inline]
fn with_driver<R>(f: impl FnOnce(&mut SmapDriver) -> R) -> R {
    DRIVER.with::<intrman::IrqCtrl, R>(f)
}

#[cfg(target_arch = "mips")]
extern "C" fn smap_irq_cb(active_bits: u16) -> i32 {
    with_driver(|drv| drv.handle_irq(active_bits));
    1
}

fn fill_info_reply(drv: &SmapDriver) -> SmapInfoReply {
    SmapInfoReply {
        magic: RPS2_PROTO_MAGIC,
        driver_version_bcd: version_bcd(1, 0),
        link_flags: drv.link_flags,
        mac: drv.mac,
        phy_addr: drv.phy_addr,
        _pad0: 0,
        phy_bmsr: drv.phy_bmsr,
        phy_anlpar: drv.phy_anlpar,
        speed_rev: drv.speed_rev,
        speed_caps: drv.speed_caps,
        tx_frames: drv.tx_frames,
        rx_frames: drv.rx_frames,
        rx_drops: drv.rx_drops,
        tx_errors: drv.tx_errors,
        rx_queued: drv.rx_queued(),
        irq_count: drv.irq_count,
        tx_ring_free: drv.tx_ring_free(),
        _reserved: [0; 3],
    }
}

extern "C" fn smap_rpc_dispatch(func_id: i32, data: *mut c_void, size: i32) -> *mut c_void {
    let out_buf = RPC_BUF.as_ptr().cast::<u8>();
    if data.is_null() || size < 0 {
        let reply = SmapTxReply {
            magic: RPS2_PROTO_MAGIC,
            status: status::ERR_BAD_MAGIC,
            tx_frames: 0,
            rx_queued: 0,
        };
        unsafe {
            ptr::write_unaligned(out_buf.cast::<SmapTxReply>(), reply);
        }
        return out_buf.cast();
    }
    let rx_size = (size as usize).min(SMAP_RX_BATCH_BUF_BYTES);

    match func_id {
        smap_op::GET_INFO | smap_op::POLL_LINK => {
            // Perform slow MDIO PHY reads with IRQs ENABLED, then apply under short IRQ lock.
            let (hw_ready, phy_addr) = with_driver(|drv| (drv.hw_ready, drv.phy_addr));
            let phy = hw_ready.then(|| SmapDriver::read_phy_status_unlocked(phy_addr));
            let reply = with_driver(|drv| {
                if let Some((bmsr, anlpar)) = phy {
                    drv.apply_phy_link(bmsr, anlpar);
                }
                drv.poll_rx_hw();
                drv.reclaim_tx_bds();
                fill_info_reply(drv)
            });
            unsafe {
                ptr::write_unaligned(out_buf.cast::<SmapInfoReply>(), reply);
            }
            out_buf.cast()
        }
        smap_op::TX_FRAME => {
            let hdr_sz = size_of::<SmapFrameHeader>();
            let (st, tx_frames, rx_queued) = if rx_size < hdr_sz {
                (status::ERR_BAD_MAGIC, 0, 0)
            } else {
                let hdr = unsafe { ptr::read_unaligned(data.cast::<SmapFrameHeader>()) };
                let frame_len = usize::from(hdr.frame_len);
                if hdr.magic != RPS2_PROTO_MAGIC
                    || frame_len > SMAP_MAX_ETH_FRAME
                    || hdr_sz + frame_len > rx_size
                {
                    (status::ERR_TOO_LARGE, 0, 0)
                } else {
                    let frame = unsafe {
                        core::slice::from_raw_parts(data.cast::<u8>().add(hdr_sz), frame_len)
                    };
                    // Retry with IRQs enabled if TX ring/SRAM is momentarily full.
                    let mut final_res = status::ERR_BUSY;
                    let mut tx_cnt = 0u32;
                    let mut rx_q = 0u32;
                    for attempt in 0..16 {
                        let (res, tf, rq) = with_driver(|drv| {
                            let r = match drv.try_tx_submit_frame(frame) {
                                Ok(()) => status::OK,
                                Err(code) => code,
                            };
                            drv.poll_rx_hw();
                            (r, drv.tx_frames, drv.rx_queued())
                        });
                        final_res = res;
                        tx_cnt = tf;
                        rx_q = rq;
                        if res != status::ERR_BUSY || attempt == 15 {
                            if res == status::ERR_BUSY {
                                with_driver(|drv| drv.tx_errors = drv.tx_errors.wrapping_add(1));
                            }
                            break;
                        }
                        #[cfg(target_arch = "mips")]
                        unsafe {
                            let _ = thbase::delay_thread(100);
                        }
                    }
                    (final_res, tx_cnt, rx_q)
                }
            };
            let reply = SmapTxReply {
                magic: RPS2_PROTO_MAGIC,
                status: st,
                tx_frames,
                rx_queued,
            };
            unsafe {
                ptr::write_unaligned(out_buf.cast::<SmapTxReply>(), reply);
            }
            out_buf.cast()
        }
        smap_op::RX_BATCH => {
            let out = unsafe { core::slice::from_raw_parts_mut(out_buf, SMAP_RX_BATCH_BUF_BYTES) };
            let mut cursor = size_of::<SmapRxBatchHeader>();
            let mut count = 0u16;

            let (remaining, link_flags) = with_driver(|drv| {
                drv.poll_rx_hw();
                while (count as usize) < SMAP_RX_MAX_BATCH {
                    let Some(next) = drv.pop_rx_into_packed(out, cursor) else {
                        break;
                    };
                    cursor = next;
                    count += 1;
                }
                (drv.rx_queued(), drv.link_flags)
            });

            let hdr = SmapRxBatchHeader {
                magic: RPS2_PROTO_MAGIC,
                frame_count: count,
                link_flags,
                remaining_queued: remaining,
                total_bytes: cursor as u32,
            };
            out[..16].copy_from_slice(&hdr.to_le_bytes());
            out_buf.cast()
        }
        _ => out_buf.cast(),
    }
}

extern "C" fn smap_rpc_thread(_arg: *mut c_void) {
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
            service_id::NET_FRAME_BRIDGE,
            smap_rpc_dispatch,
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
        if (caps & speed::CAP_SMAP) == 0 {
            let _ = stdio::iop_printf(
                c"[rps2_smap] SMAP capability absent (caps=0x%04X)\n".as_ptr().cast(),
                u32::from(caps),
            );
            return ModuleStatus::NoResident.as_raw();
        }

        let mut mac = [0u8; 6];
        let mac_ok = rps2dev9::read_mac(mac.as_mut_ptr()) == 0;

        let active_mac = with_driver(|drv| {
            drv.init_hardware(mac, mac_ok, rev, caps);
            drv.mac
        });

        let irq_mask = smap::INTR_RXEND | smap::INTR_RXDNV | smap::INTR_TXEND | smap::INTR_EMAC3;
        let irq_slot = rps2dev9::register_irq(smap::INTR_ALL, smap_irq_cb);
        if irq_slot < 0 {
            with_driver(|drv| drv.shutdown_hardware());
            return ModuleStatus::NoResident.as_raw();
        }
        rps2dev9::enable_irq_mask(irq_mask);

        let param = IopThreadParam {
            attr: TH_ATTR_C,
            option: 0,
            entry: smap_rpc_thread,
            stack_size: 0x1000,
            priority: 30,
        };
        let tid = thbase::create_thread(&param);
        if tid <= 0 || thbase::start_thread(tid, ptr::null_mut()) != 0 {
            if tid > 0 {
                let _ = thbase::delete_thread(tid);
            }
            rps2dev9::disable_irq_mask(irq_mask);
            let _ = rps2dev9::unregister_irq(irq_slot);
            with_driver(|drv| drv.shutdown_hardware());
            return ModuleStatus::NoResident.as_raw();
        }

        let _ = stdio::iop_printf(
            c"[rps2_smap] resident v1.00 (sid=0x%08X mac=%02X:%02X:%02X:%02X:%02X:%02X)\n"
                .as_ptr()
                .cast(),
            service_id::NET_FRAME_BRIDGE,
            u32::from(active_mac[0]),
            u32::from(active_mac[1]),
            u32::from(active_mac[2]),
            u32::from(active_mac[3]),
            u32::from(active_mac[4]),
            u32::from(active_mac[5]),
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
