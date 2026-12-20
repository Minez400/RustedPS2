//! Pure-Rust Bootable PlayStation 2 ISO9660 (ECMA-119) + `SYSTEM.CNF` disc image builder.
//! Produces valid ISO images bootable in PCSX2, Open PS2 Loader (OPL), and real consoles
//! without requiring external `mkisofs` or `genisoimage`.

const SECTOR_SIZE: usize = 2048;
const PVD_SECTOR: u32 = 16;
const TERM_SECTOR: u32 = 17;
const L_PATH_SECTOR: u32 = 18;
const M_PATH_SECTOR: u32 = 19;
const ROOT_DIR_SECTOR: u32 = 20;
const FIRST_DATA_SECTOR: u32 = 21;
/// Standard 150-sector (300 KiB) ECMA-119 / PS2 optical post-gap preventing read-ahead overruns.
const POST_GAP_SECTORS: u32 = 150;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ps2VideoStandard {
    Ntsc,
    Pal,
}

impl Ps2VideoStandard {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ntsc => "NTSC",
            Self::Pal => "PAL",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Ps2IsoConfig {
    pub volume_id: String,
    pub boot_elf_name: String,
    pub boot_elf_bytes: Vec<u8>,
    pub video_standard: Ps2VideoStandard,
    pub version: String,
}

#[derive(Clone, Debug)]
pub struct IsoFile {
    pub iso_name: String,
    pub data: Vec<u8>,
}

/// Formats standard PlayStation 2 `SYSTEM.CNF` pointing `BOOT2` to `cdrom0:\<ELF>;1`.
pub fn format_system_cnf(
    boot_elf_name: &str,
    video_standard: Ps2VideoStandard,
    version: &str,
) -> String {
    let upper = sanitize_iso_filename(boot_elf_name);
    format!(
        "BOOT2 = cdrom0:\\{upper};1\r\nVER = {version}\r\nVMODE = {}\r\n",
        video_standard.as_str()
    )
}

fn sanitize_iso_filename(raw: &str) -> String {
    let trimmed = raw.strip_suffix(";1").unwrap_or(raw);
    trimmed
        .chars()
        .map(|c| {
            let u = c.to_ascii_uppercase();
            if u.is_ascii_alphanumeric() || u == '.' || u == '_' {
                u
            } else {
                '_'
            }
        })
        .collect()
}

fn write_both_u16(dst: &mut [u8], val: u16) {
    dst[0..2].copy_from_slice(&val.to_le_bytes());
    dst[2..4].copy_from_slice(&val.to_be_bytes());
}

fn write_both_u32(dst: &mut [u8], val: u32) {
    dst[0..4].copy_from_slice(&val.to_le_bytes());
    dst[4..8].copy_from_slice(&val.to_be_bytes());
}

fn write_padded_ascii(dst: &mut [u8], text: &str) {
    dst.fill(b' ');
    let bytes = text.as_bytes();
    let n = bytes.len().min(dst.len());
    dst[..n].copy_from_slice(&bytes[..n]);
}

fn build_dir_record(lba: u32, data_len: u32, is_dir: bool, file_id: &[u8]) -> Vec<u8> {
    let mut rec_len = 33 + file_id.len();
    if rec_len % 2 == 1 {
        rec_len += 1;
    }
    let mut rec = vec![0u8; rec_len];
    rec[0] = rec_len as u8;
    write_both_u32(&mut rec[2..10], lba);
    write_both_u32(&mut rec[10..18], data_len);
    // Recording timestamp: 2026-11-25 00:00:00 UTC (years since 1900 = 126)
    rec[18..25].copy_from_slice(&[126, 11, 25, 0, 0, 0, 0]);
    rec[25] = if is_dir { 0x02 } else { 0x00 };
    write_both_u16(&mut rec[28..32], 1); // volume sequence number
    rec[32] = file_id.len() as u8;
    rec[33..33 + file_id.len()].copy_from_slice(file_id);
    rec
}

struct PlacedFile {
    iso_id: String,
    lba: u32,
    data: Vec<u8>,
}

fn validate_iso_filename(raw: &str) -> Result<String, String> {
    let clean = sanitize_iso_filename(raw);
    if clean.is_empty() {
        return Err(format!("ISO9660 filename '{raw}' sanitized to empty string"));
    }
    if clean.len() > 31 {
        return Err(format!(
            "ISO9660 filename '{clean}' exceeds 31-character PS2/ISO9660 limit"
        ));
    }
    Ok(clean)
}

/// Builds a complete bootable PlayStation 2 ISO9660 disc image in memory.
/// Places `SYSTEM.CNF;1` first in physical data sectors, followed by the boot ELF and extra files.
pub fn build_ps2_iso(config: &Ps2IsoConfig, extra_files: &[IsoFile]) -> Result<Vec<u8>, String> {
    if config.boot_elf_bytes.is_empty() {
        return Err("boot ELF payload cannot be empty".into());
    }
    let boot_name = validate_iso_filename(&config.boot_elf_name)?;
    if boot_name == "SYSTEM.CNF" {
        return Err("boot ELF filename cannot be 'SYSTEM.CNF'".into());
    }
    let system_cnf = format_system_cnf(&boot_name, config.video_standard, &config.version);

    // Physical write order: SYSTEM.CNF first, then boot ELF, then extra assets
    let mut physical_files: Vec<(String, Vec<u8>)> = Vec::with_capacity(2 + extra_files.len());
    physical_files.push(("SYSTEM.CNF;1".to_string(), system_cnf.into_bytes()));
    physical_files.push((format!("{boot_name};1"), config.boot_elf_bytes.clone()));
    for f in extra_files {
        let name = format!("{};1", validate_iso_filename(&f.iso_name)?);
        if physical_files.iter().any(|(existing, _)| existing == &name) {
            return Err(format!("duplicate ISO9660 root filename '{name}'"));
        }
        physical_files.push((name, f.data.clone()));
    }

    let mut next_lba = FIRST_DATA_SECTOR;
    let mut placed: Vec<PlacedFile> = Vec::with_capacity(physical_files.len());
    for (iso_id, data) in physical_files {
        let sectors = (data.len().div_ceil(SECTOR_SIZE).max(1)) as u32;
        placed.push(PlacedFile {
            iso_id,
            lba: next_lba,
            data,
        });
        next_lba += sectors;
    }

    let total_sectors = (next_lba + POST_GAP_SECTORS) as usize;
    let mut iso = vec![0u8; total_sectors * SECTOR_SIZE];

    // Build Root Directory sector (entries must be sorted lexicographically by file identifier)
    let mut dir_bytes = Vec::with_capacity(SECTOR_SIZE);
    dir_bytes.extend_from_slice(&build_dir_record(
        ROOT_DIR_SECTOR,
        SECTOR_SIZE as u32,
        true,
        &[0x00],
    ));
    dir_bytes.extend_from_slice(&build_dir_record(
        ROOT_DIR_SECTOR,
        SECTOR_SIZE as u32,
        true,
        &[0x01],
    ));

    let mut dir_order: Vec<usize> = (0..placed.len()).collect();
    dir_order.sort_by(|&a, &b| placed[a].iso_id.cmp(&placed[b].iso_id));
    for idx in dir_order {
        let pf = &placed[idx];
        let size_u32 = u32::try_from(pf.data.len())
            .map_err(|_| format!("ISO9660 file '{}' exceeds 4 GiB limit", pf.iso_id))?;
        let rec = build_dir_record(pf.lba, size_u32, false, pf.iso_id.as_bytes());
        if dir_bytes.len() + rec.len() > SECTOR_SIZE {
            return Err("root directory exceeds single ISO9660 sector (too many root files)".into());
        }
        dir_bytes.extend_from_slice(&rec);
    }
    let root_off = (ROOT_DIR_SECTOR as usize) * SECTOR_SIZE;
    iso[root_off..root_off + dir_bytes.len()].copy_from_slice(&dir_bytes);

    // Sector 18: Type-L Path Table (little-endian)
    let lpath = &mut iso[(L_PATH_SECTOR as usize) * SECTOR_SIZE..];
    lpath[0] = 1; // identifier length
    lpath[1] = 0; // ext attr length
    lpath[2..6].copy_from_slice(&ROOT_DIR_SECTOR.to_le_bytes());
    lpath[6..8].copy_from_slice(&1u16.to_le_bytes());
    lpath[8] = 0x00;

    // Sector 19: Type-M Path Table (big-endian)
    let mpath = &mut iso[(M_PATH_SECTOR as usize) * SECTOR_SIZE..];
    mpath[0] = 1;
    mpath[1] = 0;
    mpath[2..6].copy_from_slice(&ROOT_DIR_SECTOR.to_be_bytes());
    mpath[6..8].copy_from_slice(&1u16.to_be_bytes());
    mpath[8] = 0x00;

    // Sector 16: Primary Volume Descriptor
    let pvd = &mut iso[(PVD_SECTOR as usize) * SECTOR_SIZE..(PVD_SECTOR as usize + 1) * SECTOR_SIZE];
    pvd[0] = 0x01;
    pvd[1..6].copy_from_slice(b"CD001");
    pvd[6] = 0x01;
    write_padded_ascii(&mut pvd[8..40], "PLAYSTATION");
    let clean_vol_id = sanitize_iso_filename(&config.volume_id);
    let vol_id = if clean_vol_id.is_empty() {
        "RUSTEDPS2"
    } else {
        clean_vol_id.as_str()
    };
    write_padded_ascii(&mut pvd[40..72], vol_id);
    write_both_u32(&mut pvd[80..88], total_sectors as u32);
    write_both_u16(&mut pvd[120..124], 1);
    write_both_u16(&mut pvd[124..128], 1);
    write_both_u16(&mut pvd[128..132], SECTOR_SIZE as u16);
    write_both_u32(&mut pvd[132..140], 10); // root path table length
    pvd[140..144].copy_from_slice(&L_PATH_SECTOR.to_le_bytes());
    pvd[148..152].copy_from_slice(&M_PATH_SECTOR.to_be_bytes());
    let root_rec = build_dir_record(ROOT_DIR_SECTOR, SECTOR_SIZE as u32, true, &[0x00]);
    pvd[156..156 + root_rec.len()].copy_from_slice(&root_rec);
    write_padded_ascii(&mut pvd[574..702], "RUSTEDPS2");
    pvd[881] = 0x01; // File structure version

    // Sector 17: Volume Descriptor Set Terminator
    let term = &mut iso[(TERM_SECTOR as usize) * SECTOR_SIZE..];
    term[0] = 0xFF;
    term[1..6].copy_from_slice(b"CD001");
    term[6] = 0x01;

    // Copy file payloads into their sector-aligned data extents
    for pf in &placed {
        let start = (pf.lba as usize) * SECTOR_SIZE;
        iso[start..start + pf.data.len()].copy_from_slice(&pf.data);
    }

    Ok(iso)
}

/// Reads and extracts a file from an ISO9660 image's root directory by exact identifier (e.g. `"SYSTEM.CNF;1"`).
pub fn extract_iso_root_file<'a>(iso: &'a [u8], file_id: &str) -> Result<&'a [u8], String> {
    let pvd_start = (PVD_SECTOR as usize) * SECTOR_SIZE;
    let pvd = iso
        .get(pvd_start..pvd_start + SECTOR_SIZE)
        .ok_or_else(|| "ISO too short for Primary Volume Descriptor".to_string())?;
    if &pvd[0..7] != b"\x01CD001\x01" {
        return Err("missing ISO9660 PVD magic".into());
    }
    let root_lba = u32::from_le_bytes([pvd[158], pvd[159], pvd[160], pvd[161]]) as usize;
    let root_len = u32::from_le_bytes([pvd[166], pvd[167], pvd[168], pvd[169]]) as usize;
    let root_start = root_lba
        .checked_mul(SECTOR_SIZE)
        .ok_or_else(|| "root directory LBA overflow".to_string())?;
    let root_end = root_start
        .checked_add(root_len)
        .ok_or_else(|| "root directory length overflow".to_string())?;
    let root_bytes = iso
        .get(root_start..root_end)
        .ok_or_else(|| "root directory extent out of bounds".to_string())?;

    let mut pos = 0usize;
    while pos < root_bytes.len() {
        let rec_len = root_bytes[pos] as usize;
        if rec_len == 0 {
            // ISO9660 zero-pads remaining bytes of a sector; advance to the next 2048-byte sector.
            let next_sector = ((pos / SECTOR_SIZE) + 1) * SECTOR_SIZE;
            if next_sector >= root_bytes.len() {
                break;
            }
            pos = next_sector;
            continue;
        }
        if rec_len < 33 {
            return Err("corrupt ISO9660 directory record shorter than 33 bytes".into());
        }
        let rec_end = pos
            .checked_add(rec_len)
            .ok_or_else(|| "directory record offset overflow".to_string())?;
        let rec = root_bytes
            .get(pos..rec_end)
            .ok_or_else(|| "truncated directory record".to_string())?;
        let id_len = rec[32] as usize;
        let id_end = 33usize
            .checked_add(id_len)
            .ok_or_else(|| "file identifier length overflow".to_string())?;
        let id = rec
            .get(33..id_end)
            .ok_or_else(|| "truncated file identifier".to_string())?;
        if id == file_id.as_bytes() {
            let lba = u32::from_le_bytes([rec[2], rec[3], rec[4], rec[5]]) as usize;
            let len = u32::from_le_bytes([rec[10], rec[11], rec[12], rec[13]]) as usize;
            let file_start = lba
                .checked_mul(SECTOR_SIZE)
                .ok_or_else(|| format!("file LBA overflow for '{file_id}'"))?;
            let file_end = file_start
                .checked_add(len)
                .ok_or_else(|| format!("file length overflow for '{file_id}'"))?;
            return iso
                .get(file_start..file_end)
                .ok_or_else(|| format!("file extent for '{file_id}' out of bounds"));
        }
        pos = rec_end;
    }

    Err(format!("file '{file_id}' not found in ISO9660 root directory"))
}
