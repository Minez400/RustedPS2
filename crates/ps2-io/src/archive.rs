//! Zero-allocation `#![no_std]` streaming archives (`.rpak`, POSIX ustar `.tar`, PKZIP Store `.zip`)
//! over any [`VfsReadSeek`] backing stream (`cdrom0:`, `mass:`, `host:`, or in-memory slice).

use core::convert::TryInto;

use ps2_formats::fnv1a_64;

use crate::fileio::{SeekFrom, VfsReadSeek};
use crate::rpak_stream::RpakStreamIndex;
use crate::vfs::VfsError;

const ZIP_LOCAL_SIG: u32 = 0x0403_4B50;
const ZIP_CD_SIG: u32 = 0x0201_4B50;
const ZIP_EOCD_SIG: u32 = 0x0605_4B50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveKind {
    Rpak,
    Tar,
    ZipStore,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveError {
    Io(VfsError),
    InvalidHeader,
    NotFound,
    BufferTooSmall,
    TooManyEntries,
    UnsupportedCompression,
}

impl From<VfsError> for ArchiveError {
    fn from(value: VfsError) -> Self {
        Self::Io(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArchiveEntryMeta {
    pub name_hash: u64,
    pub data_offset: u64,
    pub size_bytes: u32,
    pub comp_size_bytes: u32,
    pub method: u16,
    pub name_buf: [u8; 64],
    pub name_len: u8,
}

impl Default for ArchiveEntryMeta {
    fn default() -> Self {
        Self {
            name_hash: 0,
            data_offset: 0,
            size_bytes: 0,
            comp_size_bytes: 0,
            method: 0,
            name_buf: [0; 64],
            name_len: 0,
        }
    }
}

impl ArchiveEntryMeta {
    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name_buf[..self.name_len as usize]).unwrap_or("")
    }

    fn set_name_parts(&mut self, prefix: &[u8], name: &[u8]) {
        let mut n = 0usize;
        for &b in prefix {
            if n < self.name_buf.len() {
                self.name_buf[n] = b;
                n += 1;
            }
        }
        if !prefix.is_empty() && n < self.name_buf.len() {
            self.name_buf[n] = b'/';
            n += 1;
        }
        for &b in name {
            if n < self.name_buf.len() {
                self.name_buf[n] = b;
                n += 1;
            }
        }
        // Keep `name()` valid UTF-8 if truncation split a multi-byte sequence.
        while n > 0 && core::str::from_utf8(&self.name_buf[..n]).is_err() {
            n -= 1;
        }
        self.name_len = n as u8;
    }
}

fn trim_c_nul(raw: &[u8]) -> &[u8] {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    &raw[..end]
}

fn parse_octal(raw: &[u8]) -> Result<u64, ArchiveError> {
    let mut val = 0u64;
    let mut seen = false;
    for &b in raw {
        if b == 0 || b == b' ' {
            if seen {
                break;
            }
            continue;
        }
        if !(b'0'..=b'7').contains(&b) {
            return Err(ArchiveError::InvalidHeader);
        }
        val = val
            .checked_mul(8)
            .and_then(|v| v.checked_add(u64::from(b - b'0')))
            .ok_or(ArchiveError::InvalidHeader)?;
        seen = true;
    }
    Ok(val)
}

fn hash_concat(prefix: &[u8], name: &[u8]) -> Result<u64, ArchiveError> {
    let mut tmp = [0u8; 256];
    let mut cur = 0usize;
    if !prefix.is_empty() {
        if prefix.len() + 1 >= tmp.len() {
            return Err(ArchiveError::InvalidHeader);
        }
        tmp[..prefix.len()].copy_from_slice(prefix);
        cur += prefix.len();
        tmp[cur] = b'/';
        cur += 1;
    }
    let copy_len = name.len().min(tmp.len() - cur);
    tmp[cur..cur + copy_len].copy_from_slice(&name[..copy_len]);
    cur += copy_len;
    let s = core::str::from_utf8(&tmp[..cur]).map_err(|_| ArchiveError::InvalidHeader)?;
    Ok(fnv1a_64(s))
}

fn read_entry_bytes<R: VfsReadSeek>(
    reader: &mut R,
    entry: ArchiveEntryMeta,
    out: &mut [u8],
) -> Result<usize, ArchiveError> {
    if entry.method != 0 {
        return Err(ArchiveError::UnsupportedCompression);
    }
    let sz = entry.size_bytes as usize;
    if out.len() < sz {
        return Err(ArchiveError::BufferTooSmall);
    }
    reader.seek(SeekFrom::Set(
        i32::try_from(entry.data_offset).map_err(|_| ArchiveError::InvalidHeader)?,
    ))?;
    reader.read_exact(&mut out[..sz])?;
    Ok(sz)
}

/// Streaming POSIX ustar `.tar` archive index backed by any [`VfsReadSeek`] stream.
pub struct TarReader<const MAX_ENTRIES: usize> {
    entries: [ArchiveEntryMeta; MAX_ENTRIES],
    count: usize,
}

impl<const MAX_ENTRIES: usize> TarReader<MAX_ENTRIES> {
    pub fn open<R: VfsReadSeek>(reader: &mut R) -> Result<Self, ArchiveError> {
        let mut entries = [ArchiveEntryMeta::default(); MAX_ENTRIES];
        let mut count = 0usize;
        let mut offset = 0u64;
        let mut hdr = [0u8; 512];

        loop {
            let off_i32 = i32::try_from(offset).map_err(|_| ArchiveError::InvalidHeader)?;
            let _ = reader.seek(SeekFrom::Set(off_i32))?;
            let mut got = 0usize;
            while got < 512 {
                let n = reader.read(&mut hdr[got..])?;
                if n == 0 {
                    break;
                }
                got += n;
            }
            if got == 0 {
                break;
            }
            if got < 512 {
                return Err(ArchiveError::InvalidHeader);
            }
            if hdr.iter().all(|&b| b == 0) {
                break;
            }

            let expected_sum = parse_octal(&hdr[148..156])? as u32;
            let mut sum = 0u32;
            for (idx, &b) in hdr.iter().enumerate() {
                sum += if (148..156).contains(&idx) {
                    u32::from(b' ')
                } else {
                    u32::from(b)
                };
            }
            if sum != expected_sum {
                return Err(ArchiveError::InvalidHeader);
            }

            let size = parse_octal(&hdr[124..136])?;
            let typeflag = hdr[156];
            let data_offset = offset.checked_add(512).ok_or(ArchiveError::InvalidHeader)?;
            if typeflag == 0 || typeflag == b'0' {
                if count >= MAX_ENTRIES {
                    return Err(ArchiveError::TooManyEntries);
                }
                let name = trim_c_nul(&hdr[0..100]);
                // Only POSIX ustar headers (`"ustar\0"` or `"ustar "`) store a path prefix at 345..500;
                // GNU tar / v7 tar store atime/ctime/sparse metadata in those bytes.
                let is_ustar = &hdr[257..263] == b"ustar\0" || &hdr[257..263] == b"ustar ";
                let prefix = if is_ustar {
                    trim_c_nul(&hdr[345..500])
                } else {
                    &[]
                };
                let mut meta = ArchiveEntryMeta {
                    name_hash: hash_concat(prefix, name)?,
                    data_offset,
                    size_bytes: u32::try_from(size).map_err(|_| ArchiveError::InvalidHeader)?,
                    comp_size_bytes: u32::try_from(size).map_err(|_| ArchiveError::InvalidHeader)?,
                    method: 0,
                    name_buf: [0; 64],
                    name_len: 0,
                };
                meta.set_name_parts(prefix, name);
                entries[count] = meta;
                count += 1;
            }
            let padded = size
                .checked_next_multiple_of(512)
                .ok_or(ArchiveError::InvalidHeader)?;
            offset = data_offset
                .checked_add(padded)
                .ok_or(ArchiveError::InvalidHeader)?;
        }

        Ok(Self { entries, count })
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.count
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn find(&self, path: &str) -> Result<ArchiveEntryMeta, ArchiveError> {
        let h = fnv1a_64(path);
        self.entries[..self.count]
            .iter()
            .copied()
            .find(|e| e.name_hash == h)
            .ok_or(ArchiveError::NotFound)
    }

    pub fn read_entry<R: VfsReadSeek>(
        &self,
        reader: &mut R,
        path: &str,
        out: &mut [u8],
    ) -> Result<usize, ArchiveError> {
        read_entry_bytes(reader, self.find(path)?, out)
    }
}

/// Streaming PKZIP Store/Deflate reader scanning EOCD + Central Directory zero-alloc with
/// lazy Local File Header resolution and CRC-32 verification.
pub struct ZipStoreReader<const MAX_ENTRIES: usize> {
    entries: [ArchiveEntryMeta; MAX_ENTRIES],
    crc32s: [u32; MAX_ENTRIES],
    lfh_offsets: [u32; MAX_ENTRIES],
    total_len: u64,
    count: usize,
}

impl<const MAX_ENTRIES: usize> ZipStoreReader<MAX_ENTRIES> {
    pub fn open<R: VfsReadSeek>(reader: &mut R, total_len: u64) -> Result<Self, ArchiveError> {
        if total_len < 22 {
            return Err(ArchiveError::InvalidHeader);
        }
        let scan_len = (total_len.min(1024)) as usize;
        let scan_start = total_len - scan_len as u64;
        let mut tail = [0u8; 1024];
        reader.seek(SeekFrom::Set(
            i32::try_from(scan_start).map_err(|_| ArchiveError::InvalidHeader)?,
        ))?;
        reader.read_exact(&mut tail[..scan_len])?;

        let eocd_pos = (0..=scan_len.saturating_sub(22))
            .rev()
            .find(|&i| {
                u32::from_le_bytes(tail[i..i + 4].try_into().unwrap()) == ZIP_EOCD_SIG
                    && {
                        let clen =
                            u16::from_le_bytes(tail[i + 20..i + 22].try_into().unwrap()) as usize;
                        i + 22 + clen == scan_len
                    }
            })
            .ok_or(ArchiveError::InvalidHeader)?;

        let total_entries =
            u16::from_le_bytes(tail[eocd_pos + 10..eocd_pos + 12].try_into().unwrap()) as usize;
        let cd_size = u32::from_le_bytes(tail[eocd_pos + 12..eocd_pos + 16].try_into().unwrap());
        let cd_offset = u32::from_le_bytes(tail[eocd_pos + 16..eocd_pos + 20].try_into().unwrap());
        let cd_end = u64::from(cd_offset)
            .checked_add(u64::from(cd_size))
            .ok_or(ArchiveError::InvalidHeader)?;
        if cd_end > total_len {
            return Err(ArchiveError::InvalidHeader);
        }
        if total_entries > MAX_ENTRIES {
            return Err(ArchiveError::TooManyEntries);
        }

        let mut entries = [ArchiveEntryMeta::default(); MAX_ENTRIES];
        let mut crc32s = [0u32; MAX_ENTRIES];
        let mut lfh_offsets = [0u32; MAX_ENTRIES];
        let mut cur = cd_offset;
        let mut cd_hdr = [0u8; 46];
        let mut name_tmp = [0u8; 256];

        for idx in 0..total_entries {
            if u64::from(cur).saturating_add(46) > total_len {
                return Err(ArchiveError::InvalidHeader);
            }
            reader.seek(SeekFrom::Set(
                i32::try_from(cur).map_err(|_| ArchiveError::InvalidHeader)?,
            ))?;
            reader.read_exact(&mut cd_hdr)?;
            if u32::from_le_bytes(cd_hdr[0..4].try_into().unwrap()) != ZIP_CD_SIG {
                return Err(ArchiveError::InvalidHeader);
            }
            let gp_flag = u16::from_le_bytes(cd_hdr[8..10].try_into().unwrap());
            if (gp_flag & 0x0001) != 0 {
                return Err(ArchiveError::UnsupportedCompression);
            }
            let method = u16::from_le_bytes(cd_hdr[10..12].try_into().unwrap());
            let expected_crc = u32::from_le_bytes(cd_hdr[16..20].try_into().unwrap());
            let comp_sz = u32::from_le_bytes(cd_hdr[20..24].try_into().unwrap());
            let uncomp_sz = u32::from_le_bytes(cd_hdr[24..28].try_into().unwrap());
            if method == 0 && comp_sz != uncomp_sz {
                return Err(ArchiveError::InvalidHeader);
            }
            let name_len = u16::from_le_bytes(cd_hdr[28..30].try_into().unwrap()) as usize;
            let extra_len = u16::from_le_bytes(cd_hdr[30..32].try_into().unwrap()) as u32;
            let comment_len = u16::from_le_bytes(cd_hdr[32..34].try_into().unwrap()) as u32;
            let local_off = u32::from_le_bytes(cd_hdr[42..46].try_into().unwrap());

            if name_len > name_tmp.len()
                || u64::from(local_off).saturating_add(30) > total_len
            {
                return Err(ArchiveError::InvalidHeader);
            }
            reader.read_exact(&mut name_tmp[..name_len])?;
            let name_slice = &name_tmp[..name_len];
            let name_str = core::str::from_utf8(name_slice).map_err(|_| ArchiveError::InvalidHeader)?;

            // Store LFH offset lazily (avoids O(N) random seeks across CD/DVD/USB during open).
            let mut meta = ArchiveEntryMeta {
                name_hash: fnv1a_64(name_str),
                data_offset: u64::from(local_off),
                size_bytes: uncomp_sz,
                comp_size_bytes: comp_sz,
                method,
                name_buf: [0; 64],
                name_len: 0,
            };
            meta.set_name_parts(&[], name_slice);
            entries[idx] = meta;
            crc32s[idx] = expected_crc;
            lfh_offsets[idx] = local_off;
            cur = cur
                .checked_add(46)
                .and_then(|v| v.checked_add(name_len as u32))
                .and_then(|v| v.checked_add(extra_len))
                .and_then(|v| v.checked_add(comment_len))
                .ok_or(ArchiveError::InvalidHeader)?;
        }

        Ok(Self {
            entries,
            crc32s,
            lfh_offsets,
            total_len,
            count: total_entries,
        })
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.count
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    fn find_index(&self, path: &str) -> Result<usize, ArchiveError> {
        let h = fnv1a_64(path);
        self.entries[..self.count]
            .iter()
            .position(|e| e.name_hash == h)
            .ok_or(ArchiveError::NotFound)
    }

    pub fn find(&self, path: &str) -> Result<ArchiveEntryMeta, ArchiveError> {
        Ok(self.entries[self.find_index(path)?])
    }

    fn resolve_data_offset<R: VfsReadSeek>(
        &self,
        reader: &mut R,
        idx: usize,
    ) -> Result<u64, ArchiveError> {
        let local_off = self.lfh_offsets[idx];
        let entry = self.entries[idx];
        let mut lfh = [0u8; 30];
        reader.seek(SeekFrom::Set(
            i32::try_from(local_off).map_err(|_| ArchiveError::InvalidHeader)?,
        ))?;
        reader.read_exact(&mut lfh)?;
        if u32::from_le_bytes(lfh[0..4].try_into().unwrap()) != ZIP_LOCAL_SIG {
            return Err(ArchiveError::InvalidHeader);
        }
        let l_name_len = u64::from(u16::from_le_bytes(lfh[26..28].try_into().unwrap()));
        let l_extra_len = u64::from(u16::from_le_bytes(lfh[28..30].try_into().unwrap()));
        let data_off = u64::from(local_off)
            .checked_add(30)
            .and_then(|v| v.checked_add(l_name_len))
            .and_then(|v| v.checked_add(l_extra_len))
            .ok_or(ArchiveError::InvalidHeader)?;
        let data_end = data_off
            .checked_add(u64::from(entry.comp_size_bytes))
            .ok_or(ArchiveError::InvalidHeader)?;
        if data_end > self.total_len {
            return Err(ArchiveError::InvalidHeader);
        }
        Ok(data_off)
    }

    pub fn read_entry<R: VfsReadSeek>(
        &self,
        reader: &mut R,
        path: &str,
        out: &mut [u8],
    ) -> Result<usize, ArchiveError> {
        let idx = self.find_index(path)?;
        let mut entry = self.entries[idx];
        entry.data_offset = self.resolve_data_offset(reader, idx)?;
        let written = read_entry_bytes(reader, entry, out)?;
        if crate::deflate::crc32(&out[..written]) != self.crc32s[idx] {
            return Err(ArchiveError::InvalidHeader);
        }
        Ok(written)
    }

    /// Reads either a stored (`method=0`) or DEFLATE-compressed (`method=8`) ZIP entry zero-alloc
    /// with bounds and IEEE CRC-32 verification.
    pub fn read_entry_auto<R: VfsReadSeek>(
        &self,
        reader: &mut R,
        path: &str,
        scratch_comp: &mut [u8],
        out: &mut [u8],
    ) -> Result<usize, ArchiveError> {
        let idx = self.find_index(path)?;
        let mut entry = self.entries[idx];
        entry.data_offset = self.resolve_data_offset(reader, idx)?;
        let expected_crc = self.crc32s[idx];
        match entry.method {
            0 => {
                let written = read_entry_bytes(reader, entry, out)?;
                if crate::deflate::crc32(&out[..written]) != expected_crc {
                    return Err(ArchiveError::InvalidHeader);
                }
                Ok(written)
            }
            8 => {
                let csz = entry.comp_size_bytes as usize;
                if scratch_comp.len() < csz {
                    return Err(ArchiveError::BufferTooSmall);
                }
                reader.seek(SeekFrom::Set(
                    i32::try_from(entry.data_offset).map_err(|_| ArchiveError::InvalidHeader)?,
                ))?;
                reader.read_exact(&mut scratch_comp[..csz])?;
                let written =
                    crate::deflate::inflate_raw(&scratch_comp[..csz], out).map_err(|e| match e {
                        crate::deflate::DeflateError::OutputTooSmall => ArchiveError::BufferTooSmall,
                        _ => ArchiveError::InvalidHeader,
                    })?;
                if written != entry.size_bytes as usize
                    || crate::deflate::crc32(&out[..written]) != expected_crc
                {
                    return Err(ArchiveError::InvalidHeader);
                }
                Ok(written)
            }
            _ => Err(ArchiveError::UnsupportedCompression),
        }
    }
}

enum ArchiveBackend<const MAX_ENTRIES: usize> {
    Rpak(RpakStreamIndex<MAX_ENTRIES>),
    Tar(TarReader<MAX_ENTRIES>),
    ZipStore(ZipStoreReader<MAX_ENTRIES>),
}

/// Unified mounted archive facade (`RPAK` / `.tar` / `.zip`).
pub struct MountedArchive<R: VfsReadSeek, const MAX_ENTRIES: usize> {
    reader: R,
    backend: ArchiveBackend<MAX_ENTRIES>,
}

impl<R: VfsReadSeek, const MAX_ENTRIES: usize> MountedArchive<R, MAX_ENTRIES> {
    pub fn mount_rpak(mut reader: R) -> Result<Self, ArchiveError> {
        let idx = RpakStreamIndex::open(&mut reader)?;
        Ok(Self {
            reader,
            backend: ArchiveBackend::Rpak(idx),
        })
    }

    pub fn mount_tar(mut reader: R) -> Result<Self, ArchiveError> {
        let idx = TarReader::open(&mut reader)?;
        Ok(Self {
            reader,
            backend: ArchiveBackend::Tar(idx),
        })
    }

    pub fn mount_zip(mut reader: R, total_len: u64) -> Result<Self, ArchiveError> {
        let idx = ZipStoreReader::open(&mut reader, total_len)?;
        Ok(Self {
            reader,
            backend: ArchiveBackend::ZipStore(idx),
        })
    }

    pub const fn kind(&self) -> ArchiveKind {
        match &self.backend {
            ArchiveBackend::Rpak(_) => ArchiveKind::Rpak,
            ArchiveBackend::Tar(_) => ArchiveKind::Tar,
            ArchiveBackend::ZipStore(_) => ArchiveKind::ZipStore,
        }
    }

    pub fn read(&mut self, path: &str, out: &mut [u8]) -> Result<usize, ArchiveError> {
        match &self.backend {
            ArchiveBackend::Rpak(idx) => {
                let entry = idx.find_by_name(path)?;
                Ok(idx.read_entry_into(&mut self.reader, entry, out)?)
            }
            ArchiveBackend::Tar(idx) => idx.read_entry(&mut self.reader, path, out),
            ArchiveBackend::ZipStore(idx) => idx.read_entry(&mut self.reader, path, out),
        }
    }

    /// Reads an entry with automatic DEFLATE decompression for `method=8` ZIP entries.
    pub fn read_auto(
        &mut self,
        path: &str,
        scratch_comp: &mut [u8],
        out: &mut [u8],
    ) -> Result<usize, ArchiveError> {
        match &self.backend {
            ArchiveBackend::ZipStore(idx) => {
                idx.read_entry_auto(&mut self.reader, path, scratch_comp, out)
            }
            _ => self.read(path, out),
        }
    }
}
