//! High-level CRC32-protected `SaveSlot` API (`mc0:` / `mc1:` with automatic 3D icon + `host:` fallback).

#[cfg(target_arch = "mips")]
use core::fmt::Write;
#[cfg(target_arch = "mips")]
use ps2_engine::fmt_stack::StackWriter;
#[cfg(target_arch = "mips")]
use ps2_hal::critical::CriticalBorrowCell;
#[cfg(target_arch = "mips")]
use ps2_io::fileio::VfsReadSeek;

#[cfg(target_arch = "mips")]
use crate::fs::{Fs, OpenFlags};
#[cfg(target_arch = "mips")]
use crate::mc::{McIconSys, McRpcError, McType, SeekFrom};
use crate::mc::{McCardInfo, McPort};

pub const SAVE_MAGIC: [u8; 4] = *b"R2SV";
pub const SAVE_HEADER_BYTES: usize = 16;
pub const SAVE_MAX_SLOT_BYTES: usize = 4096;

#[cfg(target_arch = "mips")]
static SAVE_SCRATCH: CriticalBorrowCell<[u8; SAVE_MAX_SLOT_BYTES]> =
    CriticalBorrowCell::new([0u8; SAVE_MAX_SLOT_BYTES]);

/// Storage backend actually used by [`save_slot`] or [`load_slot`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveBackend {
    Mc0,
    Mc1,
    Host,
}

/// Explicit diagnostic state for a PlayStation 2 Memory Card port (`mc0:` / `mc1:`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveSlotStatus {
    /// Formatted PS2 Memory Card detected and ready with `free_clusters` KB available.
    Ready { free_clusters: i32 },
    /// PS2 Memory Card detected but unformatted (`McPort::format` required).
    Unformatted,
    /// Non-PS2 card (e.g. PS1 card / PocketStation) or no card inserted.
    NotPresent,
    /// `MCMAN`/`XMCMAN` IOP RPC driver is not loaded or failed to initialize.
    NoCardDriver,
    /// Host unit-test environment (uses in-memory `SaveBackend::Host` store).
    HostMemory,
}

#[cfg(not(target_arch = "mips"))]
mod host_store {
    use ps2_hal::critical::CriticalBorrowCell;

    use super::SAVE_MAX_SLOT_BYTES;

    const MAX_HOST_SLOTS: usize = 8;

    #[derive(Clone, Copy)]
    struct HostEntry {
        used: bool,
        id_len: u8,
        id: [u8; 20],
        data_len: u16,
        data: [u8; SAVE_MAX_SLOT_BYTES],
    }

    impl HostEntry {
        const EMPTY: Self = Self {
            used: false,
            id_len: 0,
            id: [0; 20],
            data_len: 0,
            data: [0; SAVE_MAX_SLOT_BYTES],
        };

        fn matches(&self, slot_id: &str) -> bool {
            self.used && &self.id[..usize::from(self.id_len)] == slot_id.as_bytes()
        }
    }

    struct Store {
        slots: [HostEntry; MAX_HOST_SLOTS],
        next_evict: usize,
    }

    static HOST_SAVES: CriticalBorrowCell<Store> = CriticalBorrowCell::new(Store {
        slots: [HostEntry::EMPTY; MAX_HOST_SLOTS],
        next_evict: 0,
    });

    pub fn write(slot_id: &str, framed: &[u8]) -> bool {
        if slot_id.len() > 20 || framed.len() > SAVE_MAX_SLOT_BYTES {
            return false;
        }
        HOST_SAVES.with_lock(|store| {
            let idx = store
                .slots
                .iter()
                .position(|s| s.matches(slot_id))
                .or_else(|| store.slots.iter().position(|s| !s.used))
                .unwrap_or_else(|| {
                    let ev = store.next_evict % MAX_HOST_SLOTS;
                    store.next_evict = store.next_evict.wrapping_add(1);
                    ev
                });
            let entry = &mut store.slots[idx];
            entry.used = true;
            entry.id_len = slot_id.len() as u8;
            entry.id[..slot_id.len()].copy_from_slice(slot_id.as_bytes());
            entry.data_len = framed.len() as u16;
            entry.data[..framed.len()].copy_from_slice(framed);
            true
        })
    }

    pub fn read(slot_id: &str, dst: &mut [u8]) -> Option<usize> {
        HOST_SAVES.with_lock(|store| {
            let entry = store.slots.iter().find(|s| s.matches(slot_id))?;
            let n = usize::from(entry.data_len);
            if dst.len() < n {
                return None;
            }
            dst[..n].copy_from_slice(&entry.data[..n]);
            Some(n)
        })
    }

    pub fn remove(slot_id: &str) -> bool {
        HOST_SAVES.with_lock(|store| {
            if let Some(entry) = store.slots.iter_mut().find(|s| s.matches(slot_id)) {
                entry.used = false;
                entry.id_len = 0;
                entry.data_len = 0;
                true
            } else {
                false
            }
        })
    }

    pub fn clear_all() {
        HOST_SAVES.with_lock(|store| {
            for entry in &mut store.slots {
                entry.used = false;
                entry.id_len = 0;
                entry.data_len = 0;
            }
            store.next_evict = 0;
        });
    }
}

/// Clears all in-memory host saves (useful for isolating host unit tests).
#[cfg(not(target_arch = "mips"))]
pub fn clear_host_saves() {
    host_store::clear_all();
}

/// Typed error returned by [`save_slot`], [`load_slot`], [`encode_save_frame`], and [`decode_save_frame`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveError {
    InvalidSlotId,
    BufferTooSmall,
    NotFound,
    CorruptedCrc,
    VersionMismatch { expected: u16, found: u16 },
    IoFailed,
}

/// Standard IEEE 802.3 CRC32 delegating to `ps2_io::deflate::crc32` (256-entry LUT, `#![no_std]`).
#[inline]
pub fn crc32_ieee(data: &[u8]) -> u32 {
    ps2_io::deflate::crc32(data)
}

/// Validates a safe PS2 Memory Card / host save slot identifier (`1..=20` ASCII alphanumeric / `_` / `-`).
pub fn is_valid_slot_id(slot_id: &str) -> bool {
    let b = slot_id.as_bytes();
    if b.is_empty() || b.len() > 20 {
        return false;
    }
    b.iter()
        .all(|&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// Encodes `payload` into `out` as `[R2SV (4B) | version (u16 LE) | reserved (u16) | len (u32 LE) | crc32 (u32 LE) | payload]`.
pub fn encode_save_frame(version: u16, payload: &[u8], out: &mut [u8]) -> Result<usize, SaveError> {
    let total = SAVE_HEADER_BYTES
        .checked_add(payload.len())
        .ok_or(SaveError::BufferTooSmall)?;
    if out.len() < total {
        return Err(SaveError::BufferTooSmall);
    }
    let crc = crc32_ieee(payload);
    out[0..4].copy_from_slice(&SAVE_MAGIC);
    out[4..6].copy_from_slice(&version.to_le_bytes());
    out[6..8].copy_from_slice(&0u16.to_le_bytes());
    out[8..12].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    out[12..16].copy_from_slice(&crc.to_le_bytes());
    out[16..total].copy_from_slice(payload);
    Ok(total)
}

/// Decodes and CRC32-verifies a [`encode_save_frame`] buffer of any version, returning
/// `(version, payload_len)` so callers can migrate legacy saves cleanly.
pub fn decode_save_frame_any(raw: &[u8], out: &mut [u8]) -> Result<(u16, usize), SaveError> {
    if raw.len() < SAVE_HEADER_BYTES || raw[0..4] != SAVE_MAGIC {
        return Err(SaveError::CorruptedCrc);
    }
    let found = u16::from_le_bytes([raw[4], raw[5]]);
    let len = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]) as usize;
    let stored_crc = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
    let end = SAVE_HEADER_BYTES
        .checked_add(len)
        .ok_or(SaveError::CorruptedCrc)?;
    if raw.len() < end {
        return Err(SaveError::CorruptedCrc);
    }
    let payload = &raw[SAVE_HEADER_BYTES..end];
    if crc32_ieee(payload) != stored_crc {
        return Err(SaveError::CorruptedCrc);
    }
    if out.len() < len {
        return Err(SaveError::BufferTooSmall);
    }
    out[..len].copy_from_slice(payload);
    Ok((found, len))
}

/// Decodes and validates a [`encode_save_frame`] buffer, checking magic, version, bounds, and CRC32.
pub fn decode_save_frame(
    raw: &[u8],
    expected_version: u16,
    out: &mut [u8],
) -> Result<usize, SaveError> {
    if raw.len() < SAVE_HEADER_BYTES || raw[0..4] != SAVE_MAGIC {
        return Err(SaveError::CorruptedCrc);
    }
    let found = u16::from_le_bytes([raw[4], raw[5]]);
    if found != expected_version {
        return Err(SaveError::VersionMismatch {
            expected: expected_version,
            found,
        });
    }
    let (_, len) = decode_save_frame_any(raw, out)?;
    Ok(len)
}

#[cfg(target_arch = "mips")]
fn read_all_mc(f: &mut crate::mc::McSaveFile, out: &mut [u8]) -> Option<usize> {
    let mut total = 0usize;
    while total < out.len() {
        let n = f.read(&mut out[total..]).ok()?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Some(total)
}

#[cfg(target_arch = "mips")]
fn read_all_fs(f: &mut crate::fs::FileHandle, out: &mut [u8]) -> Result<usize, SaveError> {
    let mut total = 0usize;
    while total < out.len() {
        let n = f.read(&mut out[total..]).map_err(|_| SaveError::IoFailed)?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

#[cfg(target_arch = "mips")]
fn write_all_fs(f: &mut crate::fs::FileHandle, mut data: &[u8]) -> Result<(), SaveError> {
    while !data.is_empty() {
        let n = f.write(data).map_err(|_| SaveError::IoFailed)?;
        if n == 0 {
            return Err(SaveError::IoFailed);
        }
        data = &data[n..];
    }
    Ok(())
}

/// Returns an explicit [`SaveSlotStatus`] diagnostic for a Memory Card port (`mc0:` / `mc1:`).
pub fn probe_mc_status(port: McPort) -> SaveSlotStatus {
    #[cfg(target_arch = "mips")]
    {
        if port.init().is_err() {
            return SaveSlotStatus::NoCardDriver;
        }
        let mut info = match port.info() {
            Ok(i) => i,
            Err(_) => match port.info() {
                Ok(i) => i,
                Err(_) => return SaveSlotStatus::NotPresent,
            },
        };
        if info.changed_since_last_poll {
            if let Ok(settled) = port.info() {
                info = settled;
            }
        }
        if info.card_type != McType::Ps2 {
            SaveSlotStatus::NotPresent
        } else if !info.formatted {
            SaveSlotStatus::Unformatted
        } else {
            SaveSlotStatus::Ready {
                free_clusters: info.free_clusters,
            }
        }
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = port;
        SaveSlotStatus::HostMemory
    }
}

/// Probes a Memory Card slot (`mc0:` / `mc1:`), settling `ChangedCard` state before returning.
/// Returns `Some(info)` when a formatted PlayStation 2 Memory Card is ready for I/O.
pub fn probe_mc_port(port: McPort) -> Option<McCardInfo> {
    #[cfg(target_arch = "mips")]
    {
        if port.init().is_err() {
            return None;
        }
        // Retry once on transient SIO2/ChangedCard settlement right after XMCSERV boot.
        let mut info = match port.info() {
            Ok(i) => i,
            Err(_) => port.info().ok()?,
        };
        if info.changed_since_last_poll {
            if let Ok(settled) = port.info() {
                info = settled;
            }
        }
        (info.card_type == McType::Ps2 && info.formatted).then_some(info)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = port;
        None
    }
}

#[cfg(target_arch = "mips")]
fn open_mc_retry(port: McPort, path: &str, flags: OpenFlags) -> Result<crate::mc::McSaveFile, McRpcError> {
    match port.open(path, flags) {
        Err(McRpcError::ChangedCard) => {
            let _ = port.info();
            port.open(path, flags)
        }
        other => other,
    }
}

/// Returns `true` iff `raw` contains a syntactically valid, CRC32-verified save frame.
#[cfg(target_arch = "mips")]
fn is_valid_save_frame(raw: &[u8]) -> bool {
    if raw.len() < SAVE_HEADER_BYTES || raw[0..4] != SAVE_MAGIC {
        return false;
    }
    let len = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]) as usize;
    let stored_crc = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
    let Some(end) = SAVE_HEADER_BYTES.checked_add(len) else {
        return false;
    };
    if raw.len() < end {
        return false;
    }
    crc32_ieee(&raw[SAVE_HEADER_BYTES..end]) == stored_crc
}

#[cfg(target_arch = "mips")]
fn write_mc_file(port: McPort, path: &str, data: &[u8]) -> bool {
    let _ = port.delete(path);
    let flags = OpenFlags::WRONLY.or(OpenFlags::CREAT);
    let Ok(mut f) = open_mc_retry(port, path, flags) else {
        return false;
    };
    f.write_all(data).is_ok()
}

#[cfg(target_arch = "mips")]
fn try_save_mc(
    port: McPort,
    slot: &SaveSlot<'_>,
    scratch: &mut [u8; SAVE_MAX_SLOT_BYTES],
    framed_len: usize,
) -> bool {
    let Some(info) = probe_mc_port(port) else {
        return false;
    };
    // Require enough free 1 KB clusters to hold SAVE.TMP alongside any existing SAVE.BIN
    // before touching the existing save file.
    let needed_clusters = (framed_len.div_ceil(1024) + 2) as i32;
    if info.free_clusters >= 0 && info.free_clusters < needed_clusters {
        return false;
    }

    let slot_id = slot.slot_id;
    let mut dir = StackWriter::<48>::new();
    let _ = write!(dir, "/{slot_id}");
    if matches!(port.mkdir(dir.as_str()), Err(McRpcError::ChangedCard)) {
        let _ = port.info();
        let _ = port.mkdir(dir.as_str());
    }

    let mut tmp_path = StackWriter::<64>::new();
    let _ = write!(tmp_path, "/{slot_id}/SAVE.TMP");
    let mut bin_path = StackWriter::<64>::new();
    let _ = write!(bin_path, "/{slot_id}/SAVE.BIN");

    let framed = &scratch[..framed_len];
    // Phase 1: Stage complete new frame into SAVE.TMP while existing SAVE.BIN stays untouched.
    if !write_mc_file(port, tmp_path.as_str(), framed) {
        let _ = port.delete(tmp_path.as_str());
        return false;
    }
    // Phase 2: Replace SAVE.BIN (MCMAN lacks O_TRUNC/rename). If this fails (e.g. power loss),
    // SAVE.TMP remains intact on card as a CRC32-verified recovery backup for `try_load_mc`.
    if !write_mc_file(port, bin_path.as_str(), framed) {
        return false;
    }
    let _ = port.delete(tmp_path.as_str());

    // Only write the OSDSYS 3D icon when either `icon.sys` or `icon.ico` is missing, or when a
    // custom icon's byte length changes, avoiding unnecessary Memory Card flash wear.
    let mut sys_path = StackWriter::<64>::new();
    let _ = write!(sys_path, "/{slot_id}/icon.sys");
    let mut ico_path = StackWriter::<64>::new();
    let _ = write!(ico_path, "/{slot_id}/icon.ico");
    let has_icon_sys = open_mc_retry(port, sys_path.as_str(), OpenFlags::RDONLY).is_ok();
    let need_icon = if !has_icon_sys {
        true
    } else {
        match open_mc_retry(port, ico_path.as_str(), OpenFlags::RDONLY) {
            Err(_) => true,
            Ok(mut existing) => match slot.custom_icon {
                Some(custom) => existing.seek(SeekFrom::End(0)).ok() != Some(custom.len() as i32),
                None => false,
            },
        }
    };
    if need_icon {
        let mut title = StackWriter::<64>::new();
        let line1 = slot.title_line1.unwrap_or(slot_id);
        let line2 = slot.title_line2.unwrap_or("RustedPS2");
        if line2.is_empty() {
            let _ = write!(title, "{line1}");
        } else {
            let _ = write!(title, "{line1}\n{line2}");
        }
        let icon_sys = McIconSys::new(title.as_str(), "icon.ico");
        if let Some(custom_ico) = slot.custom_icon {
            let _ = port.write_save_icon(dir.as_str(), &icon_sys, custom_ico);
        } else {
            // `SAVE.BIN` is already committed; safely reuse `scratch` to stream the 3D cube icon.
            let _ = port.write_cube_save_icon(dir.as_str(), &icon_sys, slot.icon_color, scratch);
        }
    }
    true
}

#[cfg(target_arch = "mips")]
fn try_load_mc(port: McPort, slot_id: &str, raw_out: &mut [u8]) -> Option<usize> {
    if probe_mc_port(port).is_none() {
        return None;
    }
    let mut bin_path = StackWriter::<64>::new();
    let _ = write!(bin_path, "/{slot_id}/SAVE.BIN");
    let mut bin_len = None;
    if let Ok(mut f) = open_mc_retry(port, bin_path.as_str(), OpenFlags::RDONLY) {
        if let Some(n) = read_all_mc(&mut f, raw_out) {
            if n >= SAVE_HEADER_BYTES && is_valid_save_frame(&raw_out[..n]) {
                return Some(n);
            }
            if n >= SAVE_HEADER_BYTES {
                bin_len = Some(n);
            }
        }
    }
    // Recover from `SAVE.TMP` if `SAVE.BIN` is missing or was interrupted mid-write.
    let mut tmp_path = StackWriter::<64>::new();
    let _ = write!(tmp_path, "/{slot_id}/SAVE.TMP");
    if let Ok(mut f) = open_mc_retry(port, tmp_path.as_str(), OpenFlags::RDONLY) {
        if let Some(n) = read_all_mc(&mut f, raw_out) {
            if n >= SAVE_HEADER_BYTES && is_valid_save_frame(&raw_out[..n]) {
                return Some(n);
            }
        }
    }
    // If `SAVE.BIN` existed with corrupt data and no valid `SAVE.TMP` exists, re-read `SAVE.BIN`
    // so caller receives `SaveError::CorruptedCrc` rather than silently hiding corruption.
    if bin_len.is_some() {
        if let Ok(mut f) = open_mc_retry(port, bin_path.as_str(), OpenFlags::RDONLY) {
            if let Some(n) = read_all_mc(&mut f, raw_out) {
                return (n >= SAVE_HEADER_BYTES).then_some(n);
            }
        }
    }
    None
}

/// Fluent PlayStation 2 save-slot builder supporting custom OSDSYS titles, 3D icon colors/meshes,
/// CRC32 framing, automatic `mc0:` -> `mc1:` -> `host:` fallback, and multi-version `load_any`.
#[derive(Clone, Copy, Debug)]
pub struct SaveSlot<'a> {
    pub(crate) slot_id: &'a str,
    pub(crate) title_line1: Option<&'a str>,
    pub(crate) title_line2: Option<&'a str>,
    pub(crate) icon_color: [u8; 4],
    pub(crate) custom_icon: Option<&'a [u8]>,
}

impl<'a> SaveSlot<'a> {
    #[inline]
    pub const fn new(slot_id: &'a str) -> Self {
        Self {
            slot_id,
            title_line1: None,
            title_line2: None,
            icon_color: [80, 192, 255, 255],
            custom_icon: None,
        }
    }

    /// Sets the two-line title displayed in the PlayStation 2 BIOS Memory Card browser (OSDSYS).
    #[inline]
    pub const fn title(mut self, line1: &'a str, line2: &'a str) -> Self {
        self.title_line1 = Some(line1);
        self.title_line2 = Some(line2);
        self
    }

    /// Sets the RGBA tint of the auto-generated 3D Memory Card cube icon (`0..=255`).
    #[inline]
    pub const fn icon_color(mut self, rgba: [u8; 4]) -> Self {
        self.icon_color = rgba;
        self
    }

    /// Supplies a custom raw PS2 `.ico` binary instead of the built-in 3D cube icon.
    #[inline]
    pub const fn icon_bytes(mut self, ico: &'a [u8]) -> Self {
        self.custom_icon = Some(ico);
        self
    }

    /// Returns explicit diagnostic status for both PlayStation 2 Memory Card slots `(mc0, mc1)`.
    #[inline]
    pub fn diagnose() -> (SaveSlotStatus, SaveSlotStatus) {
        (probe_mc_status(McPort::SLOT0), probe_mc_status(McPort::SLOT1))
    }

    /// Removes this slot from the host in-memory save store (returns `true` if previously present).
    #[cfg(not(target_arch = "mips"))]
    #[inline]
    pub fn remove_host(self) -> bool {
        host_store::remove(self.slot_id)
    }

    /// Saves `payload` with version header + CRC32 to `mc0:`, then `mc1:`, falling back to `host:`.
    /// On host builds (`cfg(not(target_arch = "mips"))`), persists into a thread-safe in-memory
    /// store returning `Ok(SaveBackend::Host)` so game save/load flows can be unit-tested directly.
    pub fn save(self, version: u16, payload: &[u8]) -> Result<SaveBackend, SaveError> {
        if !is_valid_slot_id(self.slot_id) {
            return Err(SaveError::InvalidSlotId);
        }
        if payload.len() > SAVE_MAX_SLOT_BYTES - SAVE_HEADER_BYTES {
            return Err(SaveError::BufferTooSmall);
        }

        #[cfg(target_arch = "mips")]
        {
            let mut buf = SAVE_SCRATCH.try_borrow_mut().ok_or(SaveError::IoFailed)?;
            let total = encode_save_frame(version, payload, &mut *buf)?;
            if try_save_mc(McPort::SLOT0, &self, &mut buf, total) {
                return Ok(SaveBackend::Mc0);
            }
            if try_save_mc(McPort::SLOT1, &self, &mut buf, total) {
                return Ok(SaveBackend::Mc1);
            }
            let mut host_path = StackWriter::<64>::new();
            let _ = write!(host_path, "host:{}_save.bin", self.slot_id);
            let flags = OpenFlags::WRONLY.or(OpenFlags::CREAT).or(OpenFlags::TRUNC);
            let mut f = Fs::open(host_path.as_str(), flags).map_err(|_| SaveError::IoFailed)?;
            write_all_fs(&mut f, &buf[..total])?;
            Ok(SaveBackend::Host)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let mut buf = [0u8; SAVE_MAX_SLOT_BYTES];
            let total = encode_save_frame(version, payload, &mut buf)?;
            if host_store::write(self.slot_id, &buf[..total]) {
                Ok(SaveBackend::Host)
            } else {
                Err(SaveError::IoFailed)
            }
        }
    }

    fn load_inner(
        self,
        expected_version: Option<u16>,
        out: &mut [u8],
    ) -> Result<(u16, usize, SaveBackend), SaveError> {
        if !is_valid_slot_id(self.slot_id) {
            return Err(SaveError::InvalidSlotId);
        }
        #[cfg(target_arch = "mips")]
        {
            let mut buf = SAVE_SCRATCH.try_borrow_mut().ok_or(SaveError::IoFailed)?;
            let decode = |raw: &[u8], out: &mut [u8]| -> Result<(u16, usize), SaveError> {
                match expected_version {
                    Some(ver) => decode_save_frame(raw, ver, out).map(|len| (ver, len)),
                    None => decode_save_frame_any(raw, out),
                }
            };
            if let Some(n) = try_load_mc(McPort::SLOT0, self.slot_id, &mut *buf) {
                let (ver, len) = decode(&buf[..n], out)?;
                return Ok((ver, len, SaveBackend::Mc0));
            }
            if let Some(n) = try_load_mc(McPort::SLOT1, self.slot_id, &mut *buf) {
                let (ver, len) = decode(&buf[..n], out)?;
                return Ok((ver, len, SaveBackend::Mc1));
            }
            let mut host_path = StackWriter::<64>::new();
            let _ = write!(host_path, "host:{}_save.bin", self.slot_id);
            let mut f =
                Fs::open(host_path.as_str(), OpenFlags::RDONLY).map_err(|_| SaveError::NotFound)?;
            let n = read_all_fs(&mut f, &mut *buf)?;
            let (ver, len) = decode(&buf[..n], out)?;
            Ok((ver, len, SaveBackend::Host))
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let mut buf = [0u8; SAVE_MAX_SLOT_BYTES];
            let n = host_store::read(self.slot_id, &mut buf).ok_or(SaveError::NotFound)?;
            let (ver, len) = match expected_version {
                Some(ver) => decode_save_frame(&buf[..n], ver, out).map(|len| (ver, len))?,
                None => decode_save_frame_any(&buf[..n], out)?,
            };
            Ok((ver, len, SaveBackend::Host))
        }
    }

    /// Loads and CRC32-verifies a save of any schema version, returning `(version, len, backend)`.
    pub fn load_any(self, out: &mut [u8]) -> Result<(u16, usize, SaveBackend), SaveError> {
        self.load_inner(None, out)
    }

    /// Loads and CRC32-verifies a save requiring exact `expected_version` (never modifies `out` on `VersionMismatch`).
    pub fn load(self, expected_version: u16, out: &mut [u8]) -> Result<(usize, SaveBackend), SaveError> {
        let (_, len, backend) = self.load_inner(Some(expected_version), out)?;
        Ok((len, backend))
    }
}

/// Saves `payload` with version header + CRC32 to `mc0:`, then `mc1:`, falling back to `host:` in PCSX2.
pub fn save_slot(slot_id: &str, version: u16, payload: &[u8]) -> Result<SaveBackend, SaveError> {
    SaveSlot::new(slot_id).save(version, payload)
}

/// Loads and CRC32-verifies a save slot from `mc0:`, then `mc1:`, falling back to `host:`.
pub fn load_slot(
    slot_id: &str,
    expected_version: u16,
    out: &mut [u8],
) -> Result<(usize, SaveBackend), SaveError> {
    SaveSlot::new(slot_id).load(expected_version, out)
}
