//! Sector-friendly streaming reader for `.rpak` archives over any [`VfsReadSeek`] device.
//!
//! Instead of loading an entire `.rpak` (e.g. 50+ MiB from DVD `cdrom0:` or `mass:`) into EE RAM,
//! [`RpakStreamIndex`] indexes up to `MAX_ENTRIES` directory headers using only small fixed stack
//! buffers and streams individual assets or slices on demand.

use ps2_formats::{fnv1a_64, RpakEntry, RpakHeader};

use crate::fileio::{SeekFrom, SliceReader, VfsReadSeek};
use crate::vfs::VfsError;

pub type SliceSeekReader<'a> = SliceReader<'a>;

/// Compact fixed-capacity index of entries inside a streamed `.rpak` file.
pub struct RpakStreamIndex<const MAX_ENTRIES: usize> {
    entries: [RpakEntry; MAX_ENTRIES],
    entry_count: usize,
    sector_alignment: u32,
}

impl<const MAX_ENTRIES: usize> RpakStreamIndex<MAX_ENTRIES> {
    /// Parses header and directory entries from a seekable archive without buffering payloads.
    pub fn open<R: VfsReadSeek>(reader: &mut R) -> Result<Self, VfsError> {
        let _ = reader.seek(SeekFrom::Set(0))?;
        let mut hdr_bytes = [0u8; RpakHeader::SIZE];
        reader.read_exact(&mut hdr_bytes)?;
        let header = RpakHeader::from_le_bytes(&hdr_bytes).map_err(VfsError::InvalidArchive)?;
        let count = header.entry_count as usize;
        if count > MAX_ENTRIES {
            return Err(VfsError::CorruptOffsets);
        }

        let mut entries = [RpakEntry::new(0, 0, 0, ps2_formats::AssetKind::Raw); MAX_ENTRIES];
        let mut entry_bytes = [0u8; RpakEntry::SIZE];
        for slot in entries.iter_mut().take(count) {
            reader.read_exact(&mut entry_bytes)?;
            *slot = RpakEntry::from_le_bytes(&entry_bytes).map_err(VfsError::InvalidArchive)?;
        }

        Ok(Self {
            entries,
            entry_count: count,
            sector_alignment: header.sector_alignment,
        })
    }

    #[inline]
    pub const fn entry_count(&self) -> usize {
        self.entry_count
    }

    #[inline]
    pub const fn sector_alignment(&self) -> u32 {
        self.sector_alignment
    }

    #[inline]
    pub fn find_by_name(&self, virtual_path: &str) -> Result<RpakEntry, VfsError> {
        self.find_by_hash(fnv1a_64(virtual_path))
    }

    pub fn find_by_hash(&self, name_hash: u64) -> Result<RpakEntry, VfsError> {
        self.entries[..self.entry_count]
            .iter()
            .copied()
            .find(|e| e.name_hash == name_hash)
            .ok_or(VfsError::AssetNotFound)
    }

    /// Streams a byte range starting `entry_offset` bytes into `entry` into `out_buf`.
    pub fn read_entry_chunk<R: VfsReadSeek>(
        &self,
        reader: &mut R,
        entry: RpakEntry,
        entry_offset: usize,
        out_buf: &mut [u8],
    ) -> Result<usize, VfsError> {
        let total = entry.size_bytes as usize;
        if entry_offset >= total || out_buf.is_empty() {
            return Ok(0);
        }
        let remaining = total - entry_offset;
        let want = remaining.min(out_buf.len());
        let file_off = u64::from(entry.offset_bytes) + entry_offset as u64;
        reader.read_at(file_off, &mut out_buf[..want])
    }

    /// Streams an entire indexed `.rpak` entry into `out_buf`, returning exact byte length.
    pub fn read_entry_into<R: VfsReadSeek>(
        &self,
        reader: &mut R,
        entry: RpakEntry,
        out_buf: &mut [u8],
    ) -> Result<usize, VfsError> {
        let size = entry.size_bytes as usize;
        if out_buf.len() < size {
            return Err(VfsError::CorruptOffsets);
        }
        let file_off = i32::try_from(entry.offset_bytes).map_err(|_| VfsError::CorruptOffsets)?;
        reader.seek(SeekFrom::Set(file_off))?;
        reader.read_exact(&mut out_buf[..size])?;
        Ok(size)
    }
}
