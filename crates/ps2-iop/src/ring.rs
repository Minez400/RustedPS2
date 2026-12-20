//! Original RustedPS2 EE↔IOP high-throughput packet & ring protocol (`Thin IOP + Smart EE`).
//!
//! All structures are 16-byte aligned (matching EE/IOP SIF DMA burst granularity) with explicit
//! magic, version, sequence numbers, and bounded lengths to prevent legacy RPC buffer overflows.

/// ASCII magic tag `"RPS2"` (`0x5250_5332`) identifying RustedPS2 native IOP services.
pub const RPS2_PROTO_MAGIC: u32 = 0x5250_5332;
/// Current wire protocol version.
pub const RPS2_PROTO_VERSION: u16 = 1;

/// Native RustedPS2 SIF RPC Service IDs (allocated in a clean private vendor range).
pub mod service_id {
    /// Core IOP telemetry, clock, heap query, and burst DMA loopback service (`rps2-core.irx`).
    pub const CORE_BRIDGE: u32 = 0x5250_0001;
    /// Raw Ethernet frame bridge over SPEED/SMAP (`rps2-smap.irx`).
    pub const NET_FRAME_BRIDGE: u32 = 0x5250_0002;
    /// Block sector bridge for ATA/HDD (`rps2-ata.irx`).
    pub const ATA_BLOCK_BRIDGE: u32 = 0x5250_0003;
    /// Block & HID bridge for USB OHCI (`rps2-usb.irx`).
    pub const USB_HOST_BRIDGE: u32 = 0x5250_0004;
    /// SPU2 ring audio streaming bridge (`rps2-audio.irx`).
    pub const AUDIO_RING_BRIDGE: u32 = 0x5250_0005;
}

/// Operation codes exposed by [`service_id::CORE_BRIDGE`].
pub mod core_op {
    /// Returns IOP RAM telemetry, tick counter, and protocol capabilities (`CoreInfoReply`).
    pub const QUERY_INFO: i32 = 1;
    /// Echoes an arbitrary payload with FNV-1a checksum to verify large-burst SIF integrity.
    pub const ECHO_BURST: i32 = 2;
}

/// Status codes returned in [`Rps2PacketHeader::status`].
pub mod status {
    pub const OK: i32 = 0;
    pub const ERR_BAD_MAGIC: i32 = -1;
    pub const ERR_BAD_OP: i32 = -2;
    pub const ERR_TOO_LARGE: i32 = -3;
    pub const ERR_HARDWARE: i32 = -4;
    pub const ERR_BUSY: i32 = -5;
}

/// 32-byte (2-qword) aligned envelope shared by every RustedPS2 native IOP RPC/ring packet.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rps2PacketHeader {
    pub magic: u32,
    pub version: u16,
    pub flags: u16,
    pub seq: u32,
    pub payload_len: u32,
    pub status: i32,
    pub checksum: u32,
    pub arg0: u32,
    pub arg1: u32,
}

impl Rps2PacketHeader {
    #[inline]
    pub const fn new(seq: u32, payload_len: u32) -> Self {
        Self {
            magic: RPS2_PROTO_MAGIC,
            version: RPS2_PROTO_VERSION,
            flags: 0,
            seq,
            payload_len,
            status: status::OK,
            checksum: 0,
            arg0: 0,
            arg1: 0,
        }
    }

    #[inline]
    pub const fn is_valid(&self) -> bool {
        self.magic == RPS2_PROTO_MAGIC && self.version == RPS2_PROTO_VERSION
    }
}

/// Telemetry reply payload returned by [`core_op::QUERY_INFO`] (32 bytes, 16-byte aligned).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoreInfoReply {
    pub magic: u32,
    pub proto_version: u16,
    pub driver_version_bcd: u16,
    pub total_iop_ram: u32,
    pub free_iop_ram: u32,
    pub max_free_block: u32,
    pub max_burst_bytes: u32,
    pub sys_clock_lo: u32,
    pub sys_clock_hi: u32,
}

/// Fast 32-bit FNV-1a integrity checksum for EE↔IOP burst verification (`#![no_std]`).
#[inline]
pub const fn fnv1a_32(data: &[u8]) -> u32 {
    let mut hash = 0x811C_9DC5_u32;
    let mut i = 0usize;
    while i < data.len() {
        hash ^= data[i] as u32;
        hash = hash.wrapping_mul(0x0100_0193);
        i += 1;
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{align_of, size_of};

    #[test]
    fn wire_headers_are_16_byte_aligned_and_compact() {
        assert_eq!(size_of::<Rps2PacketHeader>(), 32);
        assert_eq!(align_of::<Rps2PacketHeader>(), 16);
        assert_eq!(size_of::<CoreInfoReply>(), 32);
        assert_eq!(align_of::<CoreInfoReply>(), 16);
        assert!(Rps2PacketHeader::new(1, 512).is_valid());
    }

    #[test]
    fn fnv1a_32_matches_known_vector() {
        assert_eq!(fnv1a_32(b""), 0x811C_9DC5);
        assert_eq!(fnv1a_32(b"foobar"), 0xBF9C_F968);
        assert_eq!(fnv1a_32(b"RPS2"), 0x8E16_DCC2);
    }
}
