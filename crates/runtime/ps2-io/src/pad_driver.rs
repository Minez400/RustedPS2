//! Pure-Rust `#![no_std]` DualShock 2 driver over IOP `XSIO2MAN`/`XPADMAN` (or `SIO2MAN`/`PADMAN`).
//! Data structures, RPC opcodes, and DMA frame selection verified against
//! `ps2sdk/ee/rpc/pad/src/libpad.c` and `ee/rpc/pad/include/libpad.h`.

use crate::pad::PadStatusRaw;

pub const PAD_RPCCMD_OPEN_NEW: u32 = 0x01;
pub const PAD_RPCCMD_SET_MMODE_NEW: u32 = 0x06;
pub const PAD_RPCCMD_SET_ACTDIR_NEW: u32 = 0x07;
pub const PAD_RPCCMD_SET_ACTALIGN_NEW: u32 = 0x08;
pub const PAD_RPCCMD_CLOSE_NEW: u32 = 0x0E;
pub const PAD_RPCCMD_INIT: u32 = 0x10;

pub const PAD_RPCCMD_OPEN_OLD: u32 = 0x8000_0100;
pub const PAD_RPCCMD_SET_MMODE_OLD: u32 = 0x8000_0105;
pub const PAD_RPCCMD_SET_ACTDIR_OLD: u32 = 0x8000_0106;
pub const PAD_RPCCMD_SET_ACTALIGN_OLD: u32 = 0x8000_0107;
pub const PAD_RPCCMD_CLOSE_OLD: u32 = 0x8000_010D;

pub const PAD_STATE_DISCONN: u8 = 0x00;
pub const PAD_STATE_FINDPAD: u8 = 0x01;
pub const PAD_STATE_FINDCTP1: u8 = 0x02;
pub const PAD_STATE_EXECCMD: u8 = 0x05;
pub const PAD_STATE_STABLE: u8 = 0x06;
pub const PAD_STATE_ERROR: u8 = 0x07;

pub const PAD_RSTAT_COMPLETE: u8 = 0x00;
pub const PAD_RSTAT_FAILED: u8 = 0x01;
pub const PAD_RSTAT_BUSY: u8 = 0x02;

pub const PAD_TYPE_DIGITAL: u8 = 0x04;
pub const PAD_TYPE_ANALOG: u8 = 0x05;
pub const PAD_TYPE_DUALSHOCK: u8 = 0x07;

pub const PAD_MMODE_DIGITAL: u32 = 0;
pub const PAD_MMODE_DUALSHOCK: u32 = 1;
pub const PAD_MMODE_UNLOCK: u32 = 2;
pub const PAD_MMODE_LOCK: u32 = 3;

/// Active `PADMAN` protocol flavor negotiated with the loaded IOP module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadProto {
    New,
    Old,
}

/// 128-byte, 64-byte aligned RPC scratchpad union matching `buffer` in `libpad.c`.
#[repr(C, align(64))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadRpcBuffer {
    pub bytes: [u8; 128],
}

impl PadRpcBuffer {
    pub const fn zeroed() -> Self {
        Self { bytes: [0u8; 128] }
    }

    #[inline]
    pub fn set_word(&mut self, word_index: usize, value: u32) {
        let off = word_index * 4;
        self.bytes[off..off + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[inline]
    pub fn word(&self, word_index: usize) -> u32 {
        let off = word_index * 4;
        u32::from_le_bytes([
            self.bytes[off],
            self.bytes[off + 1],
            self.bytes[off + 2],
            self.bytes[off + 3],
        ])
    }
}

/// 128-byte DMA slot written by `rom0:XPADMAN` (`struct pad_data_new` in `libpad.c`).
#[repr(C, align(64))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadDataNew {
    pub data: [u8; 32],
    pub act_dir_data: [u32; 2],
    pub act_align_data: [u32; 2],
    pub act_data: [[u8; 4]; 8],
    pub mode_table: [u16; 4],
    pub frame: u32,
    pub find_pad_retries: u32,
    pub length: u32,
    pub mode_config: u8,
    pub mode_cur_id: u8,
    pub model: u8,
    pub button_data_ready: u8,
    pub nr_of_modes: u8,
    pub mode_cur_offs: u8,
    pub nr_of_actuators: u8,
    pub num_act_comb: u8,
    pub val_c6: u8,
    pub mode: u8,
    pub lock: u8,
    pub act_dir_size: u8,
    pub state: u8,
    pub req_state: u8,
    pub current_task: u8,
    pub run_task: u8,
    pub stat70bit: u8,
    pub padding: [u8; 11],
}

impl PadDataNew {
    pub const fn zeroed() -> Self {
        Self {
            data: [0xFFu8; 32],
            act_dir_data: [0; 2],
            act_align_data: [0; 2],
            act_data: [[0; 4]; 8],
            mode_table: [0; 4],
            frame: 0,
            find_pad_retries: 0,
            length: 0,
            mode_config: 0,
            mode_cur_id: 0,
            model: 0,
            button_data_ready: 0,
            nr_of_modes: 0,
            mode_cur_offs: 0,
            nr_of_actuators: 0,
            num_act_comb: 0,
            val_c6: 0,
            mode: 0,
            lock: 0,
            act_dir_size: 0,
            state: PAD_STATE_EXECCMD,
            req_state: PAD_RSTAT_BUSY,
            current_task: 0,
            run_task: 0,
            stat70bit: 0,
            padding: [0; 11],
        }
    }
}

/// 64-byte DMA slot written by early `rom0:PADMAN` (`struct pad_data_old` in `libpad.c`).
#[repr(C, align(64))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadDataOld {
    pub frame: u32,
    pub state: u8,
    pub req_state: u8,
    pub ok: u8,
    pub unkn7: u8,
    pub data: [u8; 32],
    pub length: u32,
    pub request: u8,
    pub ctp: u8,
    pub model: u8,
    pub correction: u8,
    pub error_count: u8,
    pub unk49: [u8; 15],
}

impl PadDataOld {
    pub const fn zeroed() -> Self {
        Self {
            frame: 0,
            state: PAD_STATE_EXECCMD,
            req_state: PAD_RSTAT_BUSY,
            ok: 0,
            unkn7: 0,
            data: [0xFFu8; 32],
            length: 0,
            request: 0,
            ctp: 0,
            model: 0,
            correction: 0,
            error_count: 0,
            unk49: [0; 15],
        }
    }
}

/// Port connection bitmap slot passed to `PAD_RPCCMD_INIT` (`struct open_slot` in `libpad.c`).
#[repr(C, align(64))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenSlot {
    pub frame: u32,
    pub open_slots: [u32; 2],
    pub padding: [u8; 116],
}

impl OpenSlot {
    pub const fn zeroed() -> Self {
        Self {
            frame: 0,
            open_slots: [0; 2],
            padding: [0; 116],
        }
    }
}

#[inline]
pub const fn select_latest_frame_index(frame0: u32, frame1: u32) -> usize {
    if (frame1.wrapping_sub(frame0) as i32) > 0 {
        1
    } else {
        0
    }
}

pub fn build_pad_init_payload(stat_buf_addr: u32) -> PadRpcBuffer {
    let mut buf = PadRpcBuffer::zeroed();
    buf.set_word(0, PAD_RPCCMD_INIT);
    buf.set_word(4, stat_buf_addr);
    buf
}

pub fn build_pad_open_payload(
    proto: PadProto,
    port: u8,
    slot: u8,
    pad_area_addr: u32,
) -> PadRpcBuffer {
    let mut buf = PadRpcBuffer::zeroed();
    buf.set_word(
        0,
        match proto {
            PadProto::New => PAD_RPCCMD_OPEN_NEW,
            PadProto::Old => PAD_RPCCMD_OPEN_OLD,
        },
    );
    buf.set_word(1, u32::from(port));
    buf.set_word(2, u32::from(slot));
    buf.set_word(4, pad_area_addr);
    buf
}

pub fn build_pad_set_main_mode_payload(
    proto: PadProto,
    port: u8,
    slot: u8,
    mode: u32,
    lock: u32,
) -> PadRpcBuffer {
    let mut buf = PadRpcBuffer::zeroed();
    buf.set_word(
        0,
        match proto {
            PadProto::New => PAD_RPCCMD_SET_MMODE_NEW,
            PadProto::Old => PAD_RPCCMD_SET_MMODE_OLD,
        },
    );
    buf.set_word(1, u32::from(port));
    buf.set_word(2, u32::from(slot));
    buf.set_word(3, mode);
    buf.set_word(4, lock);
    buf
}

pub fn build_pad_set_act_align_payload(proto: PadProto, port: u8, slot: u8) -> PadRpcBuffer {
    let mut buf = PadRpcBuffer::zeroed();
    buf.set_word(
        0,
        match proto {
            PadProto::New => PAD_RPCCMD_SET_ACTALIGN_NEW,
            PadProto::Old => PAD_RPCCMD_SET_ACTALIGN_OLD,
        },
    );
    buf.set_word(1, u32::from(port));
    buf.set_word(2, u32::from(slot));
    buf.bytes[12..18].copy_from_slice(&[0x00, 0x01, 0xFF, 0xFF, 0xFF, 0xFF]);
    buf
}

pub fn build_pad_set_act_dir_payload(
    proto: PadProto,
    port: u8,
    slot: u8,
    small: bool,
    large: u8,
) -> PadRpcBuffer {
    let mut buf = PadRpcBuffer::zeroed();
    buf.set_word(
        0,
        match proto {
            PadProto::New => PAD_RPCCMD_SET_ACTDIR_NEW,
            PadProto::Old => PAD_RPCCMD_SET_ACTDIR_OLD,
        },
    );
    buf.set_word(1, u32::from(port));
    buf.set_word(2, u32::from(slot));
    buf.bytes[12] = u8::from(small);
    buf.bytes[13] = large;
    buf
}

fn decode_raw_packet(state: u8, length: u32, bytes: &[u8; 32]) -> Option<PadStatusRaw> {
    if (state != PAD_STATE_STABLE && state != PAD_STATE_FINDCTP1) || length < 4 {
        return None;
    }
    let ok = bytes[0];
    if ok != 0 {
        return None;
    }
    let mode = bytes[1];
    let btns = u16::from_le_bytes([bytes[2], bytes[3]]);
    let pad_type = mode >> 4;
    let has_sticks = length >= 8 && pad_type != PAD_TYPE_DIGITAL;
    let (rjoy_h, rjoy_v, ljoy_h, ljoy_v) = if has_sticks {
        (bytes[4], bytes[5], bytes[6], bytes[7])
    } else {
        (128, 128, 128, 128)
    };
    let mut out = PadStatusRaw {
        ok,
        mode,
        btns,
        rjoy_h,
        rjoy_v,
        ljoy_h,
        ljoy_v,
        ..Default::default()
    };
    if length >= 20 {
        out.right_p = bytes[8];
        out.left_p = bytes[9];
        out.up_p = bytes[10];
        out.down_p = bytes[11];
        out.triangle_p = bytes[12];
        out.circle_p = bytes[13];
        out.cross_p = bytes[14];
        out.square_p = bytes[15];
        out.l1_p = bytes[16];
        out.r1_p = bytes[17];
        out.l2_p = bytes[18];
        out.r2_p = bytes[19];
    }
    Some(out)
}

/// Decodes the active double-buffered `PadDataNew` slot written by `rom0:XPADMAN`.
pub fn parse_pad_dma_new(slots: &[PadDataNew; 2]) -> Option<PadStatusRaw> {
    let idx = select_latest_frame_index(slots[0].frame, slots[1].frame);
    let slot = &slots[idx];
    decode_raw_packet(slot.state, slot.length, &slot.data)
}

/// Decodes the active double-buffered `PadDataOld` slot written by `rom0:PADMAN`.
pub fn parse_pad_dma_old(slots: &[PadDataOld; 2]) -> Option<PadStatusRaw> {
    let idx = select_latest_frame_index(slots[0].frame, slots[1].frame);
    let slot = &slots[idx];
    decode_raw_packet(slot.state, slot.length, &slot.data)
}

#[cfg(target_arch = "mips")]
mod mips_hw {
    use core::cell::UnsafeCell;
    use core::ptr::{read_volatile, write_volatile};

    use ps2_hal::mmio::{to_dma_phys_addr, to_uncached_addr};

    use super::*;
    use crate::pad::PadState;
    use crate::sif::SifServerId;
    use crate::sif_rpc::hw::{sif_bind_rpc, sif_call_rpc, sif_init_rpc, sif_load_module};
    use crate::sif_rpc::{SifRpcClientData, SifRpcHeader};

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

    static PAD_SIF: SyncCell<[AlignedClientData; 2]> =
        SyncCell::new([empty_cd(), empty_cd()]);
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
        sif_call_rpc(cd0, 1, buf_phys, 128, buf_phys, 128).ok()?;
        Some(unsafe { read_volatile(buf_uc) })
    }

    fn clear_area_uncached(port: usize, proto: PadProto) {
        let area_ptr = unsafe { PAD_AREAS.get().add(port) };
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
        port_open: [bool; 2],
        analog_configured: [bool; 2],
        act_aligned: [bool; 2],
        config_attempts: [u8; 2],
        last_rumble: [(bool, u8); 2],
    }

    impl PadDriver {
        pub const fn uninit() -> Self {
            Self {
                proto: None,
                port_open: [false; 2],
                analog_configured: [false; 2],
                act_aligned: [false; 2],
                config_attempts: [0; 2],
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
                let open_slot_uc =
                    to_uncached_addr(open_slot_ptr as usize) as *mut [OpenSlot; 2];
                unsafe { write_volatile(open_slot_uc, [OpenSlot::zeroed(), OpenSlot::zeroed()]) };
                let stat_addr = to_dma_phys_addr(open_slot_ptr as usize);
                if pad_rpc_call(build_pad_init_payload(stat_addr)).is_none() {
                    return drv;
                }
            }

            drv.proto = Some(proto);
            for port in 0..2usize {
                clear_area_uncached(port, proto);
                let area_addr = to_dma_phys_addr(unsafe { PAD_AREAS.get().add(port) as usize });
                if let Some(reply) =
                    pad_rpc_call(build_pad_open_payload(proto, port as u8, 0, area_addr))
                {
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

            let area_uc = to_uncached_addr(unsafe { PAD_AREAS.get().add(port) as usize })
                as *const PadDmaArea;

            match proto {
                PadProto::New => {
                    let slots = unsafe { read_volatile(&(*area_uc).new_slots) };
                    let idx = select_latest_frame_index(slots[0].frame, slots[1].frame);
                    let active = &slots[idx];
                    self.drive_pad_config(
                        proto,
                        port,
                        active.state,
                        active.req_state,
                        active.mode_cur_id >> 4,
                        active.nr_of_actuators,
                        state.rumble_actuators(),
                    );
                    if let Some(raw) = parse_pad_dma_new(&slots) {
                        state.update_from_raw(&raw);
                    } else {
                        state.update_from_raw(&PadStatusRaw {
                            ok: 0xFF,
                            ..Default::default()
                        });
                    }
                }
                PadProto::Old => {
                    let slots = unsafe { read_volatile(&(*area_uc).old_slots) };
                    let idx = select_latest_frame_index(slots[0].frame, slots[1].frame);
                    let active = &slots[idx];
                    self.drive_pad_config(
                        proto,
                        port,
                        active.state,
                        active.req_state,
                        active.data[1] >> 4,
                        1,
                        state.rumble_actuators(),
                    );
                    if let Some(raw) = parse_pad_dma_old(&slots) {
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
                if let Some(reply) =
                    pad_rpc_call(build_pad_set_act_align_payload(proto, port as u8, 0))
                {
                    if reply.word(5) != 0 {
                        self.act_aligned[port] = true;
                    }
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
}

#[cfg(not(target_arch = "mips"))]
mod host_stub {
    use crate::pad::{PadState, PadStatusRaw};

    /// Host-side no-op stub matching the MIPS `PadDriver` interface for host builds & tests.
    pub struct PadDriver;

    impl PadDriver {
        pub const fn uninit() -> Self {
            Self
        }

        pub fn init() -> Self {
            Self
        }

        pub fn poll(&mut self, _port: usize, _state: &mut PadState) {
            let _ = core::mem::size_of::<PadStatusRaw>();
        }
    }
}

#[cfg(target_arch = "mips")]
pub use mips_hw::PadDriver;
#[cfg(not(target_arch = "mips"))]
pub use host_stub::PadDriver;
