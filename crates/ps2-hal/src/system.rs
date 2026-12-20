//! Emotion Engine CPU / hardware / ROMVER system inspection helpers.

use crate::mem::detected_ee_ram_bytes;

/// Decoded MIPS R5900 `CP0.PRId` (register `$15`) fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EeCpuInfo {
    pub prid: u32,
    pub implementation: u8,
    pub revision_major: u8,
    pub revision_minor: u8,
}

impl EeCpuInfo {
    /// PlayStation 2 Emotion Engine R5900 `PRId` implementation ID (`0x2E`).
    pub const R5900_IMPLEMENTATION: u8 = 0x2E;

    #[inline]
    pub const fn decode_prid(prid: u32) -> Self {
        Self {
            prid,
            implementation: ((prid >> 8) & 0xFF) as u8,
            revision_major: ((prid >> 4) & 0x0F) as u8,
            revision_minor: (prid & 0x0F) as u8,
        }
    }

    #[inline]
    pub const fn is_r5900(self) -> bool {
        self.implementation == Self::R5900_IMPLEMENTATION
    }
}

/// PlayStation 2 console BIOS region identifier from byte 4 of `rom0:ROMVER`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RomRegion {
    Japan,
    Usa,
    Europe,
    Asia,
    China,
    Unknown(u8),
}

/// PlayStation 2 hardware class from byte 5 of `rom0:ROMVER`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RomMachineKind {
    /// Retail consumer console (`C`).
    Cex,
    /// Debug / Testing unit (`D`).
    Dex,
    /// Development / TOOL unit (`T` or `Z`).
    Tool,
    Unknown(u8),
}

/// Parsed 14-byte `rom0:ROMVER` string (e.g. `b"0160EC20010704"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RomVersion {
    raw: [u8; 14],
}

impl RomVersion {
    /// Parses at least 14 ASCII bytes read from `rom0:ROMVER`.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 14 {
            return None;
        }
        let mut raw = [0u8; 14];
        raw.copy_from_slice(&bytes[0..14]);
        for &b in &raw[0..4] {
            if !b.is_ascii_digit() {
                return None;
            }
        }
        Some(Self { raw })
    }

    #[inline]
    pub const fn as_bytes(&self) -> &[u8; 14] {
        &self.raw
    }

    /// Returns `(major, minor)` BIOS version numbers (e.g. `0160` -> `(1, 60)`).
    pub const fn version_digits(&self) -> (u8, u8) {
        let d0 = self.raw[0].saturating_sub(b'0');
        let d1 = self.raw[1].saturating_sub(b'0');
        let d2 = self.raw[2].saturating_sub(b'0');
        let d3 = self.raw[3].saturating_sub(b'0');
        (d0 * 10 + d1, d2 * 10 + d3)
    }

    #[inline]
    pub const fn region(&self) -> RomRegion {
        match self.raw[4] {
            b'J' => RomRegion::Japan,
            b'A' | b'U' => RomRegion::Usa,
            b'E' => RomRegion::Europe,
            b'H' => RomRegion::Asia,
            b'C' => RomRegion::China,
            other => RomRegion::Unknown(other),
        }
    }

    #[inline]
    pub const fn machine_kind(&self) -> RomMachineKind {
        match self.raw[5] {
            b'C' => RomMachineKind::Cex,
            b'D' => RomMachineKind::Dex,
            b'T' | b'Z' => RomMachineKind::Tool,
            other => RomMachineKind::Unknown(other),
        }
    }

    #[inline]
    pub const fn date_bytes(&self) -> [u8; 8] {
        [
            self.raw[6],
            self.raw[7],
            self.raw[8],
            self.raw[9],
            self.raw[10],
            self.raw[11],
            self.raw[12],
            self.raw[13],
        ]
    }
}

/// Reads MIPS EE COP0 `PRId` (`$15`), returning standard R5900 `0x0000_2E20` on host builds.
#[inline]
pub fn read_cop0_prid() -> u32 {
    #[cfg(target_arch = "mips")]
    {
        let val: u32;
        unsafe {
            core::arch::asm!(
                "mfc0 {0}, $15",
                out(reg) val,
                options(nomem, nostack, preserves_flags)
            );
        }
        val
    }
    #[cfg(not(target_arch = "mips"))]
    {
        0x0000_2E20
    }
}

/// Reads MIPS EE COP0 `Count` (`$9`), incrementing at EE CPU clock (~294.912 MHz).
#[inline]
pub fn read_cop0_count() -> u32 {
    #[cfg(target_arch = "mips")]
    {
        let val: u32;
        unsafe {
            core::arch::asm!(
                "mfc0 {0}, $9",
                out(reg) val,
                options(nomem, nostack, preserves_flags)
            );
        }
        val
    }
    #[cfg(not(target_arch = "mips"))]
    {
        0
    }
}

/// Returns decoded EE CPU information from COP0 `PRId`.
#[inline]
pub fn cpu_info() -> EeCpuInfo {
    EeCpuInfo::decode_prid(read_cop0_prid())
}

/// Returns detected physical EE main RAM size in bytes (`32 MiB`, `64 MiB`, or `128 MiB`).
#[inline]
pub fn ee_ram_bytes() -> usize {
    detected_ee_ram_bytes()
}
