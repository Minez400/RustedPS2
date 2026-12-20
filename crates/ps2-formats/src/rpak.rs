//! `.rpak` DVD-sector-aligned archive entry table and compile-time `FNV-1a 64-bit` path hashing.

use crate::header::FormatError;

/// Standard PlayStation 2 DVD / CD-ROM ISO9660 sector size in bytes.
pub const DVD_SECTOR_BYTES: u32 = 2048;

/// Standard Sony SPU2 `.vag` audio format constants.
pub const MAGIC_VAGP: [u8; 4] = *b"VAGp";
pub const VAG_HEADER_SIZE: usize = 48;
pub const VAG_BLOCK_BYTES: usize = 16;
pub const VAG_SAMPLES_PER_BLOCK: usize = 28;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    Raw = 0,
    Mesh = 1,
    Texture = 2,
    AudioVag = 3,
    Font = 5,
}

impl AssetKind {
    pub const fn from_u32(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Raw),
            1 => Some(Self::Mesh),
            2 => Some(Self::Texture),
            3 => Some(Self::AudioVag),
            5 => Some(Self::Font),
            _ => None,
        }
    }
}

/// Deterministic 32-bit FNV-1a hash usable in `const` contexts across host tools and `#![no_std]` PS2.
#[inline]
pub const fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h = 0x811C_9DC5u32;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u32;
        h = h.wrapping_mul(0x0100_0193);
        i += 1;
    }
    h
}

/// Deterministic 64-bit FNV-1a hash usable in `const` contexts on both PC cooker and `#![no_std]` PS2.
#[inline]
pub const fn fnv1a_64(input: &str) -> u64 {
    let bytes = input.as_bytes();
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
        i += 1;
    }
    hash
}

/// 32-byte (2 quadwords) `.rpak` directory table entry.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RpakEntry {
    pub name_hash: u64,
    pub offset_bytes: u32,
    pub size_bytes: u32,
    pub kind: AssetKind,
    pub flags: u32,
    pub reserved: [u32; 2],
}

impl RpakEntry {
    pub const SIZE: usize = 32;

    #[inline]
    pub const fn new(name_hash: u64, offset_bytes: u32, size_bytes: u32, kind: AssetKind) -> Self {
        Self {
            name_hash,
            offset_bytes,
            size_bytes,
            kind,
            flags: 0,
            reserved: [0; 2],
        }
    }

    pub fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[0..8].copy_from_slice(&self.name_hash.to_le_bytes());
        out[8..12].copy_from_slice(&self.offset_bytes.to_le_bytes());
        out[12..16].copy_from_slice(&self.size_bytes.to_le_bytes());
        out[16..20].copy_from_slice(&(self.kind as u32).to_le_bytes());
        out[20..24].copy_from_slice(&self.flags.to_le_bytes());
        out[24..28].copy_from_slice(&self.reserved[0].to_le_bytes());
        out[28..32].copy_from_slice(&self.reserved[1].to_le_bytes());
        out
    }

    pub fn from_le_bytes(buf: &[u8]) -> Result<Self, FormatError> {
        if buf.len() < Self::SIZE {
            return Err(FormatError::BufferTooShort {
                expected: Self::SIZE,
                found: buf.len(),
            });
        }
        let rd_u32 = |o: usize| u32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]);
        let name_hash = u64::from_le_bytes([
            buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7],
        ]);
        let raw_kind = rd_u32(16);
        let kind = AssetKind::from_u32(raw_kind).ok_or(FormatError::InvalidAssetKind(raw_kind))?;
        Ok(Self {
            name_hash,
            offset_bytes: rd_u32(8),
            size_bytes: rd_u32(12),
            kind,
            flags: rd_u32(20),
            reserved: [rd_u32(24), rd_u32(28)],
        })
    }
}
