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

/// Builds a `padPortClose(port, slot)` SIFRPC request buffer.
pub fn build_pad_close_payload(proto: PadProto, port: u8, slot: u8) -> PadRpcBuffer {
    let mut buf = PadRpcBuffer::zeroed();
    buf.set_word(
        0,
        match proto {
            PadProto::New => PAD_RPCCMD_CLOSE_NEW,
            PadProto::Old => PAD_RPCCMD_CLOSE_OLD,
        },
    );
    buf.set_word(1, u32::from(port));
    buf.set_word(2, u32::from(slot));
    buf.set_word(4, 1);
    buf
}

/// Decodes a single `PadDataNew` slot written by `rom0:XPADMAN`.
#[inline]
pub fn parse_pad_slot_new(slot: &PadDataNew) -> Option<PadStatusRaw> {
    decode_raw_packet(slot.state, slot.length, &slot.data)
}

/// Decodes a single `PadDataOld` slot written by `rom0:PADMAN`.
#[inline]
pub fn parse_pad_slot_old(slot: &PadDataOld) -> Option<PadStatusRaw> {
    decode_raw_packet(slot.state, slot.length, &slot.data)
}

/// Decodes the active double-buffered `PadDataNew` slot written by `rom0:XPADMAN`.
pub fn parse_pad_dma_new(slots: &[PadDataNew; 2]) -> Option<PadStatusRaw> {
    let idx = select_latest_frame_index(slots[0].frame, slots[1].frame);
    parse_pad_slot_new(&slots[idx])
}

/// Decodes the active double-buffered `PadDataOld` slot written by `rom0:PADMAN`.
pub fn parse_pad_dma_old(slots: &[PadDataOld; 2]) -> Option<PadStatusRaw> {
    let idx = select_latest_frame_index(slots[0].frame, slots[1].frame);
    parse_pad_slot_old(&slots[idx])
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
pub use crate::pad_driver_hw::PadDriver;
#[cfg(not(target_arch = "mips"))]
pub use host_stub::PadDriver;
