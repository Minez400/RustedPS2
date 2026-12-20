//! DVD-sector-aligned (2048-byte) `.rpak` asset archive packer and FNV-1a lookup reader.

use ps2_formats::{fnv1a_64, AssetKind, RpakEntry, RpakHeader, DVD_SECTOR_BYTES};

#[derive(Clone, Debug)]
pub struct RpakInput {
    pub virtual_path: String,
    pub kind: AssetKind,
    pub data: Vec<u8>,
}

/// Packs assets into a single contiguous `.rpak` archive with every payload aligned on a
/// 2048-byte PlayStation 2 DVD sector boundary to eliminate optical seek stalls.
pub fn pack_rpak(inputs: &[RpakInput]) -> Result<Vec<u8>, String> {
    let align = DVD_SECTOR_BYTES as usize;
    let header_and_table_bytes = RpakHeader::SIZE + inputs.len() * RpakEntry::SIZE;
    let first_data_offset = header_and_table_bytes.next_multiple_of(align);

    let mut entries = Vec::with_capacity(inputs.len());
    let mut cur_offset = first_data_offset;
    for inp in inputs {
        let size = u32::try_from(inp.data.len())
            .map_err(|_| format!("asset '{}' exceeds 4 GiB limit", inp.virtual_path))?;
        let off = u32::try_from(cur_offset)
            .map_err(|_| "archive offset exceeds 4 GiB limit".to_string())?;
        let hash = fnv1a_64(&inp.virtual_path);
        if entries.iter().any(|e: &RpakEntry| e.name_hash == hash) {
            return Err(format!("duplicate FNV-1a hash for '{}'", inp.virtual_path));
        }
        entries.push(RpakEntry::new(hash, off, size, inp.kind));
        cur_offset += inp.data.len().next_multiple_of(align).max(align);
    }

    let mut out = vec![0u8; cur_offset];
    let header = RpakHeader::new(inputs.len() as u32, DVD_SECTOR_BYTES);
    out[0..RpakHeader::SIZE].copy_from_slice(&header.to_le_bytes());

    for (i, entry) in entries.iter().enumerate() {
        let off = RpakHeader::SIZE + i * RpakEntry::SIZE;
        out[off..off + RpakEntry::SIZE].copy_from_slice(&entry.to_le_bytes());
    }

    for (entry, inp) in entries.iter().zip(inputs.iter()) {
        let start = entry.offset_bytes as usize;
        let end = start + inp.data.len();
        out[start..end].copy_from_slice(&inp.data);
    }

    Ok(out)
}

/// Looks up an asset by 64-bit FNV-1a hash inside a `.rpak` archive.
pub fn read_rpak_entry(archive: &[u8], name_hash: u64) -> Result<(RpakEntry, &[u8]), String> {
    let header = RpakHeader::from_le_bytes(archive).map_err(|e| format!("invalid .rpak: {e:?}"))?;
    let count = header.entry_count as usize;
    let table_bytes = count
        .checked_mul(RpakEntry::SIZE)
        .ok_or_else(|| "rpak entry table overflow".to_string())?;
    let table_end = RpakHeader::SIZE
        .checked_add(table_bytes)
        .ok_or_else(|| "rpak entry table overflow".to_string())?;
    if archive.len() < table_end {
        return Err("truncated .rpak entry table".into());
    }

    for i in 0..count {
        let off = RpakHeader::SIZE + i * RpakEntry::SIZE;
        let entry = RpakEntry::from_le_bytes(&archive[off..off + RpakEntry::SIZE])
            .map_err(|e| format!("corrupt .rpak entry {i}: {e:?}"))?;
        if entry.name_hash == name_hash {
            let start = entry.offset_bytes as usize;
            let end = start
                .checked_add(entry.size_bytes as usize)
                .ok_or_else(|| "rpak entry overflow".to_string())?;
            let data = archive
                .get(start..end)
                .ok_or_else(|| "rpak entry payload out of bounds".to_string())?;
            return Ok((entry, data));
        }
    }

    Err(format!("asset hash 0x{name_hash:016X} not found in .rpak"))
}
