//! PlayStation 2 Virtual File System (VFS) path normalization and `#![no_std]` zero-copy `.rpak` reader.

use ps2_formats::{fnv1a_64, FormatError, RpakEntry, RpakHeader};

/// Standard PlayStation 2 IOP device mount points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MountPoint {
    /// PCSX2 / PS2Link host filesystem (`host:`).
    Host,
    /// Optical disc ISO9660 (`cdrom0:`).
    Cdrom0,
    /// Homebrew ISO9660 CDFS driver (`cdfs:`).
    Cdfs,
    /// USB Mass Storage (`mass:/`).
    Mass,
    /// Internal PS2 HDD APA partition namespace (`hdd0:`).
    Hdd0,
    /// Mounted internal PS2 HDD PFS partition (`pfs0:/`).
    Pfs0,
    /// Memory Card Slot 1 (`mc0:`).
    Mc0,
    /// Memory Card Slot 2 (`mc1:`).
    Mc1,
    /// Console BIOS ROM (`rom0:`).
    Rom0,
}

impl MountPoint {
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Host => "host:",
            Self::Cdrom0 => "cdrom0:\\",
            Self::Cdfs => "cdfs:/",
            Self::Mass => "mass:/",
            Self::Hdd0 => "hdd0:",
            Self::Pfs0 => "pfs0:/",
            Self::Mc0 => "mc0:",
            Self::Mc1 => "mc1:",
            Self::Rom0 => "rom0:",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VfsError {
    PathTooLong,
    InvalidArchive(FormatError),
    AssetNotFound,
    CorruptOffsets,
    IoError,
}

/// Formats a PlayStation 2 IOP device path into a caller-provided stack buffer (zero heap allocation).
/// For `MountPoint::Cdrom0`, automatically converts `/` -> `\`, uppercases ASCII, and appends `;1`
/// as required by the PS2 CDVD ISO9660 driver.
pub fn format_ps2_path<'a>(
    mount: MountPoint,
    relative_path: &str,
    out_buf: &'a mut [u8],
) -> Result<&'a str, VfsError> {
    let prefix = mount.prefix().as_bytes();
    let rel = relative_path
        .trim_start_matches('/')
        .trim_start_matches('\\')
        .as_bytes();
    let needs_iso_ver =
        matches!(mount, MountPoint::Cdrom0) && !rel.is_empty() && !relative_path.ends_with(";1");
    let suffix: &[u8] = if needs_iso_ver { b";1" } else { b"" };

    let total = prefix.len() + rel.len() + suffix.len();
    if total > out_buf.len() {
        return Err(VfsError::PathTooLong);
    }

    let mut pos = 0;
    out_buf[pos..pos + prefix.len()].copy_from_slice(prefix);
    pos += prefix.len();

    for &b in rel {
        out_buf[pos] = if matches!(mount, MountPoint::Cdrom0) {
            if b == b'/' {
                b'\\'
            } else {
                b.to_ascii_uppercase()
            }
        } else {
            b
        };
        pos += 1;
    }

    out_buf[pos..pos + suffix.len()].copy_from_slice(suffix);
    pos += suffix.len();

    core::str::from_utf8(&out_buf[..pos]).map_err(|_| VfsError::PathTooLong)
}

/// Zero-copy `#![no_std]` reader over an in-memory `.rpak` archive slice (loaded from DVD/host/ROM).
pub struct RpakSliceReader<'a> {
    data: &'a [u8],
    header: RpakHeader,
}

impl<'a> RpakSliceReader<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self, VfsError> {
        let header = RpakHeader::from_le_bytes(data).map_err(VfsError::InvalidArchive)?;
        let table_bytes = (header.entry_count as usize)
            .checked_mul(RpakEntry::SIZE)
            .ok_or(VfsError::CorruptOffsets)?;
        let table_end = RpakHeader::SIZE
            .checked_add(table_bytes)
            .ok_or(VfsError::CorruptOffsets)?;
        if data.len() < table_end {
            return Err(VfsError::CorruptOffsets);
        }
        Ok(Self { data, header })
    }

    #[inline]
    pub const fn entry_count(&self) -> u32 {
        self.header.entry_count
    }

    pub fn entry_at(&self, index: u32) -> Option<RpakEntry> {
        if index >= self.header.entry_count {
            return None;
        }
        let off = RpakHeader::SIZE + (index as usize) * RpakEntry::SIZE;
        RpakEntry::from_le_bytes(&self.data[off..off + RpakEntry::SIZE]).ok()
    }

    /// Looks up a cooked asset by path hash (`fnv1a_64`) and returns a zero-copy slice into `.rpak`.
    pub fn find_by_hash(&self, path_hash: u64) -> Result<(&'a [u8], RpakEntry), VfsError> {
        let mut i = 0;
        while i < self.header.entry_count {
            if let Some(entry) = self.entry_at(i) {
                if entry.name_hash == path_hash {
                    let start = entry.offset_bytes as usize;
                    let end = start
                        .checked_add(entry.size_bytes as usize)
                        .ok_or(VfsError::CorruptOffsets)?;
                    if end > self.data.len() {
                        return Err(VfsError::CorruptOffsets);
                    }
                    return Ok((&self.data[start..end], entry));
                }
            }
            i += 1;
        }
        Err(VfsError::AssetNotFound)
    }

    #[inline]
    pub fn find_by_name(&self, name: &str) -> Result<(&'a [u8], RpakEntry), VfsError> {
        self.find_by_hash(fnv1a_64(name))
    }
}
