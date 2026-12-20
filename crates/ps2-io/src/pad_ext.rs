//! Extended DualShock 2 mode/pressure/actuator control and Multitap (`MTAPSERV`) RPCs.
//! Verified directly against `ps2sdk/ee/rpc/pad/src/libpad.c` & `ee/rpc/multitap/src/libmtap.c`.

use crate::pad_driver::PadRpcBuffer;

pub use crate::pad_driver::{build_pad_set_main_mode_payload, PadProto};

pub const MTAPSERV_PORT_OPEN: u32 = 0x8000_0901;
pub const MTAPSERV_PORT_CLOSE: u32 = 0x8000_0902;
pub const MTAPSERV_GET_CONNECTION: u32 = 0x8000_0903;

pub const PAD_RPCCMD_SET_BTNINFO_NEW: u32 = 0x0A;
pub const PAD_RPCCMD_SET_BTNINFO_OLD: u32 = 0x8000_0109;

/// Builds a 128-byte `padEnterPressMode(port, slot)` (`0xFFF`) SIFRPC request (`libpad.c:906-965`).
pub fn build_enter_press_mode_payload(proto: PadProto, port: u32, slot: u32) -> PadRpcBuffer {
    let mut buf = PadRpcBuffer::zeroed();
    let cmd = match proto {
        PadProto::Old => PAD_RPCCMD_SET_BTNINFO_OLD,
        PadProto::New => PAD_RPCCMD_SET_BTNINFO_NEW,
    };
    buf.bytes[0..4].copy_from_slice(&cmd.to_le_bytes());
    buf.bytes[4..8].copy_from_slice(&port.to_le_bytes());
    buf.bytes[8..12].copy_from_slice(&slot.to_le_bytes());
    buf.bytes[12..16].copy_from_slice(&0x0FFFu32.to_le_bytes());
    buf
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use core::ptr::{read_volatile, write_volatile};

    use super::*;
    use crate::sif_rpc::hw::{AlignedDmaBuf, SifRpcClient};

    static MTAP_OPEN_CLIENT: SifRpcClient = SifRpcClient::new();
    static MTAP_CLOSE_CLIENT: SifRpcClient = SifRpcClient::new();
    static MTAP_CONN_CLIENT: SifRpcClient = SifRpcClient::new();
    static MTAP_BUF: AlignedDmaBuf<[u32; 32]> = AlignedDmaBuf::new([0; 32]);

    pub fn mtap_init() -> bool {
        MTAP_OPEN_CLIENT
            .ensure_bound(MTAPSERV_PORT_OPEN, 4096)
            .unwrap_or(false)
            && MTAP_CLOSE_CLIENT
                .ensure_bound(MTAPSERV_PORT_CLOSE, 4096)
                .unwrap_or(false)
            && MTAP_CONN_CLIENT
                .ensure_bound(MTAPSERV_GET_CONNECTION, 4096)
                .unwrap_or(false)
    }

    fn mtap_call(client: &SifRpcClient, port: i32) -> i32 {
        if !mtap_init() {
            return -1;
        }
        MTAP_BUF.with_uncached(|buf_uc, phys| {
            let words = buf_uc.cast::<u32>();
            unsafe { write_volatile(words, port as u32) };
            if client.call_bound_uncached(1, phys, 4, phys, 8).is_err() {
                return -1;
            }
            unsafe { read_volatile(words.add(1)) as i32 }
        })
    }

    pub fn mtap_open_port(port: i32) -> bool {
        mtap_call(&MTAP_OPEN_CLIENT, port) > 0
    }

    pub fn mtap_close_port(port: i32) -> bool {
        mtap_call(&MTAP_CLOSE_CLIENT, port) > 0
    }

    pub fn mtap_is_connected(port: i32) -> bool {
        mtap_call(&MTAP_CONN_CLIENT, port) > 0
    }
}
