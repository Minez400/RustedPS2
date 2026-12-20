//! Typed EE↔IOP wire protocol for RustedPS2's native ATA/IDE HDD bridge (`rps2-ata.irx`).
//!
//! All headers are 16-byte aligned (matching SIF DMA burst granularity) so the IOP handles
//! low-level DEV9/SPEED ATA PIO/LBA28/LBA48 commands while filesystems (PFS, APA, FAT32) run
//! safely at 294 MHz on the Emotion Engine.

/// Standard ATA sector size in bytes.
pub const ATA_SECTOR_BYTES: usize = 512;
/// Maximum sectors transferred in one SIF RPC burst (`8 * 512 = 4096` bytes).
pub const ATA_MAX_BURST_SECTORS: usize = 8;
/// Maximum payload bytes in one sector read/write burst.
pub const ATA_MAX_BURST_BYTES: usize = ATA_SECTOR_BYTES * ATA_MAX_BURST_SECTORS;
/// Total 16-byte aligned RPC buffer size (`32`-byte header + `4096`-byte sector payload).
pub const ATA_RPC_BUF_BYTES: usize = 32 + ATA_MAX_BURST_BYTES;

/// Operation codes served by [`crate::ring::service_id::ATA_BLOCK_BRIDGE`].
pub mod ata_op {
    /// Probes master/slave ATA drive (`IDENTIFY DEVICE`) and returns [`super::AtaIdentifyReply`].
    pub const IDENTIFY: i32 = 1;
    /// Reads `1..=8` 512-byte sectors starting at `lba` (LBA28 or LBA48).
    pub const READ_SECTORS: i32 = 2;
    /// Writes `1..=8` 512-byte sectors starting at `lba` (LBA28 or LBA48).
    pub const WRITE_SECTORS: i32 = 3;
    /// Flushes drive write cache (`FLUSH CACHE` / `FLUSH CACHE EXT`).
    pub const FLUSH_CACHE: i32 = 4;
    /// Spins down the HDD safely (`STANDBY IMMEDIATE`).
    pub const STANDBY: i32 = 5;
}

/// Capability flags reported in [`AtaIdentifyReply::flags`].
pub mod ata_flags {
    pub const PRESENT: u32 = 1 << 0;
    pub const LBA28: u32 = 1 << 1;
    pub const LBA48: u32 = 1 << 2;
    pub const DMA_SUPPORTED: u32 = 1 << 3;
    pub const WRITE_CACHE: u32 = 1 << 4;
}

/// Reply returned by [`ata_op::IDENTIFY`] (80 bytes, 16-byte aligned).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtaIdentifyReply {
    pub magic: u32,
    pub status: i32,
    pub flags: u32,
    pub driver_version_bcd: u16,
    pub speed_rev: u16,
    pub total_sectors: u64,
    pub read_ops: u32,
    pub write_ops: u32,
    pub model: [u8; 40],
    pub raw_status: u16,
    pub ata_error: u8,
    pub probe_stage: u8,
    pub _pad: [u8; 4],
}

/// Request header for [`ata_op::READ_SECTORS`], [`ata_op::WRITE_SECTORS`], [`ata_op::FLUSH_CACHE`],
/// and [`ata_op::STANDBY`] (32 bytes, 16-byte aligned).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtaSectorReq {
    pub magic: u32,
    pub drive: u8,
    pub sector_count: u8,
    pub flags: u16,
    pub lba: u64,
    pub seq: u32,
    pub _reserved: [u32; 3],
}

/// Reply header returned by sector read/write/flush/standby operations (32 bytes, 16-byte aligned).
/// For [`ata_op::READ_SECTORS`], `sectors_done * 512` bytes of sector data immediately follow.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtaSectorReply {
    pub magic: u32,
    pub status: i32,
    pub sectors_done: u16,
    pub ata_status: u8,
    pub ata_error: u8,
    pub seq: u32,
    pub _reserved: [u32; 4],
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{align_of, size_of};

    #[test]
    fn ata_wire_structs_are_16_byte_aligned_and_bounded() {
        assert_eq!(align_of::<AtaIdentifyReply>(), 16);
        assert_eq!(size_of::<AtaIdentifyReply>(), 80);
        assert_eq!(align_of::<AtaSectorReq>(), 16);
        assert_eq!(size_of::<AtaSectorReq>(), 32);
        assert_eq!(align_of::<AtaSectorReply>(), 16);
        assert_eq!(size_of::<AtaSectorReply>(), 32);
        assert_eq!(ATA_RPC_BUF_BYTES, 4128);
    }
}
