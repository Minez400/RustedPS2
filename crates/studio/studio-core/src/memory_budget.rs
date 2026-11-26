//! Complete PlayStation 2 Hardware Budget Analyzer (32 MB EE RAM, 4 MB VRAM, 2 MB SPU2 RAM, DVD ISO)
//! and ANSI escape sequence stripper for Studio log exports.

use std::fs;
use std::path::Path;

use ps2_formats::{RpakHeader, DVD_SECTOR_BYTES};
use ps2_hal::mem::EE_USER_RAM_BASE;
use ps2_io::spu2::SPU2_RAM_TOTAL_BYTES;

use crate::project::StudioProject;
use crate::vram_model::{simulate_vram_budget, VramBudgetReport};

const EE_DEFAULT_STACK_BYTES: usize = 256 * 1024;
const DVD_SINGLE_LAYER_BYTES: u64 = 4_700_000_000;
const CD_700MB_BYTES: u64 = 700 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EeRamBudget {
    pub total_bytes: usize,
    pub bios_reserved_bytes: usize,
    pub elf_estimated_bytes: usize,
    pub stack_bytes: usize,
    pub free_bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spu2Budget {
    pub total_bytes: usize,
    pub used_bytes: usize,
    pub free_bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IsoSectorBudget {
    pub elf_bytes: u64,
    pub rpak_bytes: u64,
    pub total_bytes: u64,
    pub dvd_sectors: u64,
    pub dvd_percent: f32,
    pub cd_percent: f32,
}

#[derive(Clone, Debug)]
pub struct HardwareMemorySummary {
    pub ee: EeRamBudget,
    pub vram: VramBudgetReport,
    pub spu2: Spu2Budget,
    pub iso: IsoSectorBudget,
}

/// Computes full 4-domain hardware utilization summary for Memory & ISO Inspector.
pub fn compute_hardware_summary(
    project: &StudioProject,
    elf_bytes: usize,
    spu2_used_bytes: usize,
    rpak_bytes: usize,
) -> HardwareMemorySummary {
    let (res_w, res_h) = project.settings.default_resolution.dimensions();
    let vram = simulate_vram_budget(
        res_w,
        res_h,
        project.framebuffer_16bit,
        &project.vram_textures,
    );

    let ee_total = project.settings.ee_ram_profile.total_bytes();
    let bios_reserved_bytes = EE_USER_RAM_BASE;
    let stack_bytes = EE_DEFAULT_STACK_BYTES;
    let used_ee = bios_reserved_bytes
        .saturating_add(elf_bytes)
        .saturating_add(stack_bytes);
    let ee = EeRamBudget {
        total_bytes: ee_total,
        bios_reserved_bytes,
        elf_estimated_bytes: elf_bytes,
        stack_bytes,
        free_bytes: ee_total.saturating_sub(used_ee),
    };

    let spu2_total = SPU2_RAM_TOTAL_BYTES as usize;
    let spu2 = Spu2Budget {
        total_bytes: spu2_total,
        used_bytes: spu2_used_bytes.min(spu2_total),
        free_bytes: spu2_total.saturating_sub(spu2_used_bytes),
    };

    let total_iso_bytes = (elf_bytes as u64).saturating_add(rpak_bytes as u64);
    let sector = DVD_SECTOR_BYTES as u64;
    let dvd_sectors = total_iso_bytes.div_ceil(sector).max(16);
    let iso = IsoSectorBudget {
        elf_bytes: elf_bytes as u64,
        rpak_bytes: rpak_bytes as u64,
        total_bytes: total_iso_bytes,
        dvd_sectors,
        dvd_percent: (total_iso_bytes as f32 / DVD_SINGLE_LAYER_BYTES as f32) * 100.0,
        cd_percent: (total_iso_bytes as f32 / CD_700MB_BYTES as f32) * 100.0,
    };

    HardwareMemorySummary { ee, vram, spu2, iso }
}

/// Scans `<project_dir>/target/cooked/data.rpak` and release `.elf` on disk when available.
pub fn scan_project_build_sizes(project: &StudioProject) -> (usize, usize, usize) {
    let Some(project_root) = project.manifest_path.parent() else {
        return (128 * 1024, 0, 0);
    };
    let rpak_path = project_root.join("target/cooked/data.rpak");
    let (rpak_bytes, _entry_count) = match fs::read(&rpak_path) {
        Ok(bytes) => {
            let count = RpakHeader::from_le_bytes(&bytes)
                .map(|h| h.entry_count as usize)
                .unwrap_or(0);
            (bytes.len(), count)
        }
        Err(_) => (0, 0),
    };

    let release_elf = project_root
        .join("target/mipsel-sony-ps2-llvm/release")
        .join(format!("{}.elf", project.name));
    let workspace_elf = Path::new("target/mipsel-sony-ps2-llvm/release")
        .join(format!("{}.elf", project.name));
    let elf_bytes = fs::metadata(&release_elf)
        .or_else(|_| fs::metadata(&workspace_elf))
        .map(|m| m.len() as usize)
        .unwrap_or(128 * 1024);

    (elf_bytes, 0, rpak_bytes)
}

/// Strips ANSI CSI color/formatting escape sequences (`\x1b[...m`) from compiler/CLI logs.
pub fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                let _ = chars.next();
                for seq in chars.by_ref() {
                    if ('@'..='~').contains(&seq) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}
