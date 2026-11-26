//! PlayStation 2 Memory Card (`mc0:` / `mc1:`) path & checksummed save-slot helpers.

pub const MAGIC_PS2SAVE: [u8; 4] = *b"PS2S";
pub const SAVE_FORMAT_VERSION: u16 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McError {
    InvalidPort,
    PathTooLong,
    BufferTooSmall,
    InvalidHeader,
    ChecksumMismatch,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveSlotHeader {
    pub magic: [u8; 4],
    pub version: u16,
    pub payload_len: u16,
    pub checksum: u32,
    pub generation: u32,
}

impl SaveSlotHeader {
    pub const SIZE: usize = 16;

    pub fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[0..4].copy_from_slice(&self.magic);
        out[4..6].copy_from_slice(&self.version.to_le_bytes());
        out[6..8].copy_from_slice(&self.payload_len.to_le_bytes());
        out[8..12].copy_from_slice(&self.checksum.to_le_bytes());
        out[12..16].copy_from_slice(&self.generation.to_le_bytes());
        out
    }

    pub fn from_le_bytes(buf: &[u8]) -> Result<Self, McError> {
        if buf.len() < Self::SIZE || buf[0..4] != MAGIC_PS2SAVE {
            return Err(McError::InvalidHeader);
        }
        let version = u16::from_le_bytes([buf[4], buf[5]]);
        if version != SAVE_FORMAT_VERSION {
            return Err(McError::InvalidHeader);
        }
        Ok(Self {
            magic: MAGIC_PS2SAVE,
            version,
            payload_len: u16::from_le_bytes([buf[6], buf[7]]),
            checksum: u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]),
            generation: u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]),
        })
    }
}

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

/// Formats `mc0:/<title_id>/<file>` into a stack buffer with zero heap allocation.
pub fn format_mc_save_path<'a>(
    port: u8,
    title_id: &str,
    file: &str,
    out_buf: &'a mut [u8],
) -> Result<&'a str, McError> {
    let prefix = match port {
        0 => b"mc0:/",
        1 => b"mc1:/",
        _ => return Err(McError::InvalidPort),
    };
    let dir = title_id.trim_matches('/').as_bytes();
    let name = file.trim_matches('/').as_bytes();
    let total = prefix.len() + dir.len() + 1 + name.len();
    if total > out_buf.len() {
        return Err(McError::PathTooLong);
    }
    let mut pos = 0;
    out_buf[pos..pos + prefix.len()].copy_from_slice(prefix);
    pos += prefix.len();
    out_buf[pos..pos + dir.len()].copy_from_slice(dir);
    pos += dir.len();
    out_buf[pos] = b'/';
    pos += 1;
    out_buf[pos..pos + name.len()].copy_from_slice(name);
    pos += name.len();
    core::str::from_utf8(&out_buf[..pos]).map_err(|_| McError::PathTooLong)
}

/// Encodes a checksummed save slot packet into `out_buf` (`16B header + payload`).
pub fn encode_save_packet<'a>(
    generation: u32,
    payload: &[u8],
    out_buf: &'a mut [u8],
) -> Result<&'a [u8], McError> {
    let plen = u16::try_from(payload.len()).map_err(|_| McError::BufferTooSmall)?;
    let total = SaveSlotHeader::SIZE + payload.len();
    if out_buf.len() < total {
        return Err(McError::BufferTooSmall);
    }
    let header = SaveSlotHeader {
        magic: MAGIC_PS2SAVE,
        version: SAVE_FORMAT_VERSION,
        payload_len: plen,
        checksum: fnv1a_32(payload),
        generation,
    };
    out_buf[..SaveSlotHeader::SIZE].copy_from_slice(&header.to_le_bytes());
    out_buf[SaveSlotHeader::SIZE..total].copy_from_slice(payload);
    Ok(&out_buf[..total])
}

/// Validates checksum & header and returns `(generation, payload_slice)` zero-copy.
pub fn decode_save_packet(raw: &[u8]) -> Result<(u32, &[u8]), McError> {
    let hdr = SaveSlotHeader::from_le_bytes(raw)?;
    let end = SaveSlotHeader::SIZE + (hdr.payload_len as usize);
    let payload = raw.get(SaveSlotHeader::SIZE..end).ok_or(McError::InvalidHeader)?;
    if fnv1a_32(payload) != hdr.checksum {
        return Err(McError::ChecksumMismatch);
    }
    Ok((hdr.generation, payload))
}
