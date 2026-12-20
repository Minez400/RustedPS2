//! Hardware MIPS EE-side SIFRPC calls for DualShock 2 (`PADMAN` / `XPADMAN`).

#![cfg(target_arch = "mips")]

use core::ptr::{read_volatile, write_volatile};

use ps2_hal::mmio::{to_dma_phys_addr, to_uncached_addr};

use crate::pad::{PadState, PadStatusRaw};
use crate::pad_driver::{
    build_pad_close_payload, build_pad_init_payload, build_pad_open_payload,
    build_pad_set_act_align_payload, build_pad_set_act_dir_payload,
    build_pad_set_main_mode_payload, parse_pad_slot_new, parse_pad_slot_old,
    select_latest_frame_index, OpenSlot, PadDataNew, PadDataOld, PadProto, PadRpcBuffer,
    PAD_MMODE_DUALSHOCK, PAD_MMODE_LOCK, PAD_RSTAT_BUSY, PAD_STATE_DISCONN, PAD_STATE_STABLE,
    PAD_TYPE_ANALOG, PAD_TYPE_DUALSHOCK,
};
use crate::sif::SifServerId;
use crate::sif_cmd_hw::SyncCell;
use crate::sif_rpc::hw::{
    iop_reboot_count, sif_bind_rpc, sif_call_rpc_uncached, sif_init_rpc, sif_load_module,
};
use crate::sif_rpc::{SifRpcClientData, SifRpcHeader};

#[repr(C, align(64))]
union PadDmaArea {
    new_slots: [PadDataNew; 2],
    old_slots: [PadDataOld; 2],
}

impl PadDmaArea {
    const fn zeroed() -> Self {
        Self {
            new_slots: [PadDataNew::zeroed(), PadDataNew::zeroed()],
        }
    }
}

#[repr(C, align(64))]
struct AlignedClientData(SifRpcClientData);

const fn empty_cd() -> AlignedClientData {
    AlignedClientData(SifRpcClientData {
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
    })
}

static PAD_SIF: SyncCell<[AlignedClientData; 2]> = SyncCell::new([empty_cd(), empty_cd()]);
static PAD_RPC_BUF: SyncCell<PadRpcBuffer> = SyncCell::new(PadRpcBuffer::zeroed());
static OPEN_SLOTS: SyncCell<[OpenSlot; 2]> =
    SyncCell::new([OpenSlot::zeroed(), OpenSlot::zeroed()]);
static PAD_AREAS: SyncCell<[PadDmaArea; 2]> =
    SyncCell::new([PadDmaArea::zeroed(), PadDmaArea::zeroed()]);

fn pad_rpc_call(payload: PadRpcBuffer) -> Option<PadRpcBuffer> {
    let buf_ptr = PAD_RPC_BUF.get();
    let buf_uc = to_uncached_addr(buf_ptr as usize) as *mut PadRpcBuffer;
    let buf_phys = to_dma_phys_addr(buf_ptr as usize);
    let cd0 = unsafe { &(*PAD_SIF.get())[0].0 as *const SifRpcClientData };
    unsafe { write_volatile(buf_uc, payload) };
    sif_call_rpc_uncached(cd0, 1, buf_phys, 128, buf_phys, 128).ok()?;
    Some(unsafe { read_volatile(buf_uc) })
}

#[inline]
fn pad_area_ptr(port: usize) -> *mut PadDmaArea {
    debug_assert!(port < 2);
    // Safety: `PAD_AREAS` holds `[PadDmaArea; 2]`; cast to element pointer before `.add(port)`.
    unsafe { PAD_AREAS.get().cast::<PadDmaArea>().add(port) }
}

fn clear_area_uncached(port: usize, proto: PadProto) {
    let area_ptr = pad_area_ptr(port);
    let area_uc = to_uncached_addr(area_ptr as usize) as *mut PadDmaArea;
    unsafe {
        match proto {
            PadProto::New => write_volatile(
                &mut (*area_uc).new_slots,
                [PadDataNew::zeroed(), PadDataNew::zeroed()],
            ),
            PadProto::Old => write_volatile(
                &mut (*area_uc).old_slots,
                [PadDataOld::zeroed(), PadDataOld::zeroed()],
            ),
        }
    }
}

fn bind_any_padman_once() -> Option<(PadProto, u32)> {
    let cd0 = unsafe { &mut (*PAD_SIF.get())[0].0 as *mut SifRpcClientData };
    if sif_bind_rpc(cd0, SifServerId::PadManNew as u32).ok()? {
        return Some((PadProto::New, SifServerId::PadManNewPort2 as u32));
    }
    if sif_bind_rpc(cd0, SifServerId::PadManOld as u32).ok()? {
        return Some((PadProto::Old, SifServerId::PadManOldPort2 as u32));
    }
    None
}

fn load_pad_irx_modules() {
    // Never load SIO2MAN after XSIO2MAN — mixing versions stalls the IOP SIO2 driver.
    if sif_load_module("rom0:XSIO2MAN", "").is_ok() {
        let _ = sif_load_module("rom0:XPADMAN", "");
    } else {
        let _ = sif_load_module("rom0:SIO2MAN", "");
        let _ = sif_load_module("rom0:PADMAN", "");
    }
}

/// EE hardware controller driver managing Ports 0 & 1 via SIFRPC (`XPADMAN` / `PADMAN`).
pub struct PadDriver {
    proto: Option<PadProto>,
    iop_epoch: u32,
    port_open: [bool; 2],
    analog_configured: [bool; 2],
    act_aligned: [bool; 2],
    config_attempts: [u8; 2],
    act_align_attempts: [u8; 2],
    last_rumble: [(bool, u8); 2],
}

impl PadDriver {
    pub const fn uninit() -> Self {
        Self {
            proto: None,
            iop_epoch: u32::MAX,
            port_open: [false; 2],
            analog_configured: [false; 2],
            act_aligned: [false; 2],
            config_attempts: [0; 2],
            act_align_attempts: [0; 2],
            last_rumble: [(false, 0); 2],
        }
    }

    /// Boots SIFRPC, ensures IOP pad IRX modules are loaded, binds PADMAN, and opens ports 0 & 1.
    pub fn init() -> Self {
        let mut drv = Self::uninit();
        if sif_init_rpc().is_err() {
            return drv;
        }

        let mut found = bind_any_padman_once();
        if found.is_none() {
            load_pad_irx_modules();
            for _ in 0..64 {
                found = bind_any_padman_once();
                if found.is_some() {
                    break;
                }
                ps2_hal::syscall::spin_nops();
            }
        }

        let Some((proto, port2_sid)) = found else {
            return drv;
        };

        let cd1 = unsafe { &mut (*PAD_SIF.get())[1].0 as *mut SifRpcClientData };
        for _ in 0..64 {
            if sif_bind_rpc(cd1, port2_sid).unwrap_or(false) {
                break;
            }
        }

        if proto == PadProto::New {
            let open_slot_ptr = OPEN_SLOTS.get();
            let open_slot_uc = to_uncached_addr(open_slot_ptr as usize) as *mut [OpenSlot; 2];
            unsafe { write_volatile(open_slot_uc, [OpenSlot::zeroed(), OpenSlot::zeroed()]) };
            let stat_addr = to_dma_phys_addr(open_slot_ptr as usize);
            if pad_rpc_call(build_pad_init_payload(stat_addr)).is_none() {
                return drv;
            }
        }

        drv.proto = Some(proto);
        drv.iop_epoch = iop_reboot_count();
        for port in 0..2usize {
            clear_area_uncached(port, proto);
            let area_addr = to_dma_phys_addr(pad_area_ptr(port) as usize);
            if let Some(reply) = pad_rpc_call(build_pad_open_payload(proto, port as u8, 0, area_addr)) {
                drv.port_open[port] = reply.word(3) != 0;
            }
        }
        drv
    }

    /// Polls the hardware DMA buffer for `port` (`0` or `1`) and advances `state`.
    pub fn poll(&mut self, port: usize, state: &mut PadState) {
        if port >= 2 {
            return;
        }
        // Re-initialize PADMAN binding automatically after an IOP reboot so stale server pointers are never used.
        if self.proto.is_some() && self.iop_epoch != iop_reboot_count() {
            *self = Self::init();
        }
        let Some(proto) = self.proto else {
            state.update_from_raw(&PadStatusRaw {
                ok: 0xFF,
                ..Default::default()
            });
            return;
        };
        if !self.port_open[port] {
            state.update_from_raw(&PadStatusRaw {
                ok: 0xFF,
                ..Default::default()
            });
            return;
        }

        let area_uc = to_uncached_addr(pad_area_ptr(port) as usize) as *const PadDmaArea;

        match proto {
            PadProto::New => {
                // Read only the two 4-byte `frame` counters from uncached RAM first, then fetch
                // just the active slot (halving uncached memory reads every frame).
                let active = unsafe {
                    let s0 = core::ptr::addr_of!((*area_uc).new_slots[0]);
                    let s1 = core::ptr::addr_of!((*area_uc).new_slots[1]);
                    let f0 = read_volatile(core::ptr::addr_of!((*s0).frame));
                    let f1 = read_volatile(core::ptr::addr_of!((*s1).frame));
                    let idx = select_latest_frame_index(f0, f1);
                    read_volatile(if idx == 0 { s0 } else { s1 })
                };
                self.drive_pad_config(
                    proto,
                    port,
                    active.state,
                    active.req_state,
                    active.mode_cur_id >> 4,
                    active.nr_of_actuators,
                    state.rumble_actuators(),
                );
                if let Some(raw) = parse_pad_slot_new(&active) {
                    state.update_from_raw(&raw);
                } else {
                    state.update_from_raw(&PadStatusRaw {
                        ok: 0xFF,
                        ..Default::default()
                    });
                }
            }
            PadProto::Old => {
                let active = unsafe {
                    let s0 = core::ptr::addr_of!((*area_uc).old_slots[0]);
                    let s1 = core::ptr::addr_of!((*area_uc).old_slots[1]);
                    let f0 = read_volatile(core::ptr::addr_of!((*s0).frame));
                    let f1 = read_volatile(core::ptr::addr_of!((*s1).frame));
                    let idx = select_latest_frame_index(f0, f1);
                    read_volatile(if idx == 0 { s0 } else { s1 })
                };
                self.drive_pad_config(
                    proto,
                    port,
                    active.state,
                    active.req_state,
                    active.data[1] >> 4,
                    1,
                    state.rumble_actuators(),
                );
                if let Some(raw) = parse_pad_slot_old(&active) {
                    state.update_from_raw(&raw);
                } else {
                    state.update_from_raw(&PadStatusRaw {
                        ok: 0xFF,
                        ..Default::default()
                    });
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn drive_pad_config(
        &mut self,
        proto: PadProto,
        port: usize,
        hw_state: u8,
        req_state: u8,
        pad_type: u8,
        nr_actuators: u8,
        desired_rumble: (bool, u8),
    ) {
        if hw_state == PAD_STATE_DISCONN {
            self.analog_configured[port] = false;
            self.act_aligned[port] = false;
            self.config_attempts[port] = 0;
            self.last_rumble[port] = (false, 0);
            return;
        }
        if hw_state != PAD_STATE_STABLE || req_state == PAD_RSTAT_BUSY {
            return;
        }
        if !self.analog_configured[port] {
            if pad_type == PAD_TYPE_DUALSHOCK || pad_type == PAD_TYPE_ANALOG {
                self.analog_configured[port] = true;
                self.config_attempts[port] = 0;
            } else if self.config_attempts[port] < 6 {
                self.config_attempts[port] += 1;
                if let Some(reply) = pad_rpc_call(build_pad_set_main_mode_payload(
                    proto,
                    port as u8,
                    0,
                    PAD_MMODE_DUALSHOCK,
                    PAD_MMODE_LOCK,
                )) {
                    if reply.word(5) != 0 {
                        self.analog_configured[port] = true;
                        self.config_attempts[port] = 0;
                    }
                }
            } else {
                self.analog_configured[port] = true;
            }
            return;
        }
        if !self.act_aligned[port] && nr_actuators > 0 {
            if self.act_align_attempts[port] < 6 {
                self.act_align_attempts[port] += 1;
                if let Some(reply) =
                    pad_rpc_call(build_pad_set_act_align_payload(proto, port as u8, 0))
                {
                    if reply.word(5) != 0 {
                        self.act_aligned[port] = true;
                        self.act_align_attempts[port] = 0;
                    }
                }
            } else {
                // Stop retrying after 6 attempts so non-rumble / clone pads do not trigger a per-frame RPC loop.
                self.act_aligned[port] = true;
            }
            return;
        }
        if desired_rumble != self.last_rumble[port] {
            if let Some(reply) = pad_rpc_call(build_pad_set_act_dir_payload(
                proto,
                port as u8,
                0,
                desired_rumble.0,
                desired_rumble.1,
            )) {
                if reply.word(5) != 0 {
                    self.last_rumble[port] = desired_rumble;
                }
            }
        }
    }
}

impl Drop for PadDriver {
    fn drop(&mut self) {
        if let Some(proto) = self.proto {
            if self.iop_epoch == iop_reboot_count() {
                for port in 0..2usize {
                    if self.port_open[port] {
                        let _ = pad_rpc_call(build_pad_close_payload(proto, port as u8, 0));
                        self.port_open[port] = false;
                    }
                }
            }
        }
    }
}
