use crate::color::PixelStorageMode;

pub const FORMAT_VERSION: u16 = 1;
pub const MAGIC_RPAK: [u8; 4] = *b"RPAK";
pub const MAGIC_PS2MESH: [u8; 4] = *b"P2MS";
pub const MAGIC_PS2TEX: [u8; 4] = *b"P2TX";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatError {
    BufferTooShort { expected: usize, found: usize },
    InvalidMagic,
    UnsupportedVersion { found: u16, expected: u16 },
    InvalidPixelFormat(u8),
    InvalidAssetKind(u32),
}

fn read_u16_le(buf: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([buf[offset], buf[offset + 1]])
}

fn read_u32_le(buf: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

fn validate_magic_version(buf: &[u8], expected_magic: [u8; 4], min_len: usize) -> Result<(), FormatError> {
    if buf.len() < min_len {
        return Err(FormatError::BufferTooShort {
            expected: min_len,
            found: buf.len(),
        });
    }
    if buf[0..4] != expected_magic {
        return Err(FormatError::InvalidMagic);
    }
    let version = read_u16_le(buf, 4);
    if version != FORMAT_VERSION {
        return Err(FormatError::UnsupportedVersion {
            found: version,
            expected: FORMAT_VERSION,
        });
    }
    Ok(())
}

/// DVD/host archive header (`.rpak`), aligned to 16 bytes for direct DMA reads.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RpakHeader {
    pub magic: [u8; 4],
    pub version: u16,
    pub flags: u16,
    pub entry_count: u32,
    pub sector_alignment: u32,
}

impl RpakHeader {
    pub const SIZE: usize = 16;

    pub const fn new(entry_count: u32, sector_alignment: u32) -> Self {
        Self {
            magic: MAGIC_RPAK,
            version: FORMAT_VERSION,
            flags: 0,
            entry_count,
            sector_alignment,
        }
    }

    pub fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[0..4].copy_from_slice(&self.magic);
        out[4..6].copy_from_slice(&self.version.to_le_bytes());
        out[6..8].copy_from_slice(&self.flags.to_le_bytes());
        out[8..12].copy_from_slice(&self.entry_count.to_le_bytes());
        out[12..16].copy_from_slice(&self.sector_alignment.to_le_bytes());
        out
    }

    pub fn from_le_bytes(buf: &[u8]) -> Result<Self, FormatError> {
        validate_magic_version(buf, MAGIC_RPAK, Self::SIZE)?;
        Ok(Self {
            magic: MAGIC_RPAK,
            version: read_u16_le(buf, 4),
            flags: read_u16_le(buf, 6),
            entry_count: read_u32_le(buf, 8),
            sector_alignment: read_u32_le(buf, 12),
        })
    }
}

/// Pre-cooked VU1 mesh header (`.ps2mesh`), aligned to 16 bytes for `DMA REF` submission.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ps2MeshHeader {
    pub magic: [u8; 4],
    pub version: u16,
    pub flags: u16,
    pub vertex_count: u32,
    pub vu_chunk_count: u32,
    pub material_count: u32,
    pub reserved: [u32; 3],
}

impl Ps2MeshHeader {
    pub const SIZE: usize = 32;

    pub const fn new(vertex_count: u32, vu_chunk_count: u32, material_count: u32) -> Self {
        Self {
            magic: MAGIC_PS2MESH,
            version: FORMAT_VERSION,
            flags: 0,
            vertex_count,
            vu_chunk_count,
            material_count,
            reserved: [0; 3],
        }
    }

    pub fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[0..4].copy_from_slice(&self.magic);
        out[4..6].copy_from_slice(&self.version.to_le_bytes());
        out[6..8].copy_from_slice(&self.flags.to_le_bytes());
        out[8..12].copy_from_slice(&self.vertex_count.to_le_bytes());
        out[12..16].copy_from_slice(&self.vu_chunk_count.to_le_bytes());
        out[16..20].copy_from_slice(&self.material_count.to_le_bytes());
        out[20..24].copy_from_slice(&self.reserved[0].to_le_bytes());
        out[24..28].copy_from_slice(&self.reserved[1].to_le_bytes());
        out[28..32].copy_from_slice(&self.reserved[2].to_le_bytes());
        out
    }

    pub fn from_le_bytes(buf: &[u8]) -> Result<Self, FormatError> {
        validate_magic_version(buf, MAGIC_PS2MESH, Self::SIZE)?;
        Ok(Self {
            magic: MAGIC_PS2MESH,
            version: read_u16_le(buf, 4),
            flags: read_u16_le(buf, 6),
            vertex_count: read_u32_le(buf, 8),
            vu_chunk_count: read_u32_le(buf, 12),
            material_count: read_u32_le(buf, 16),
            reserved: [
                read_u32_le(buf, 20),
                read_u32_le(buf, 24),
                read_u32_le(buf, 28),
            ],
        })
    }
}

/// Pre-swizzled GS texture header (`.ps2tex`), aligned to 16 bytes for DMA Path 3 upload.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ps2TexHeader {
    pub magic: [u8; 4],
    pub version: u16,
    pub width: u16,
    pub height: u16,
    pub psm: PixelStorageMode,
    pub swizzled: u8,
    pub mip_levels: u8,
    pub reserved: [u8; 3],
}

impl Ps2TexHeader {
    pub const SIZE: usize = 16;

    pub const fn new(
        width: u16,
        height: u16,
        psm: PixelStorageMode,
        swizzled: bool,
        mip_levels: u8,
    ) -> Self {
        Self {
            magic: MAGIC_PS2TEX,
            version: FORMAT_VERSION,
            width,
            height,
            psm,
            swizzled: swizzled as u8,
            mip_levels,
            reserved: [0; 3],
        }
    }

    pub fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[0..4].copy_from_slice(&self.magic);
        out[4..6].copy_from_slice(&self.version.to_le_bytes());
        out[6..8].copy_from_slice(&self.width.to_le_bytes());
        out[8..10].copy_from_slice(&self.height.to_le_bytes());
        out[10] = self.psm as u8;
        out[11] = self.swizzled;
        out[12] = self.mip_levels;
        out[13..16].copy_from_slice(&self.reserved);
        out
    }

    pub fn from_le_bytes(buf: &[u8]) -> Result<Self, FormatError> {
        validate_magic_version(buf, MAGIC_PS2TEX, Self::SIZE)?;
        let raw_psm = buf[10];
        let psm = PixelStorageMode::from_u8(raw_psm)
            .ok_or(FormatError::InvalidPixelFormat(raw_psm))?;
        Ok(Self {
            magic: MAGIC_PS2TEX,
            version: read_u16_le(buf, 4),
            width: read_u16_le(buf, 6),
            height: read_u16_le(buf, 8),
            psm,
            swizzled: buf[11],
            mip_levels: buf[12],
            reserved: [buf[13], buf[14], buf[15]],
        })
    }
}
