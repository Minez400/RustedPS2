//! ELF32 and `.iopmod` binary layout constants for PlayStation 2 IOP modules (`.irx`).

use std::fmt;

pub const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
pub const ELFCLASS32: u8 = 1;
pub const ELFDATA2LSB: u8 = 1;
pub const EV_CURRENT: u8 = 1;

/// PlayStation 2 IOP relocatable executable `e_type`.
pub const ET_IOP_IRX: u16 = 0xFF80;
/// Standard static ELF executable `e_type` produced by `rust-lld`.
pub const ET_EXEC: u16 = 2;
pub const EM_MIPS: u16 = 8;

/// Standard MIPS I non-PIC `e_flags` (`EF_MIPS_NOREORDER | EF_MIPS_ABI_O32`).
pub const EF_IOP_MIPS1: u32 = 0x0000_1001;

pub const PT_LOAD: u32 = 1;
/// Program header and section type for `.iopmod` metadata.
pub const PT_IOPMOD: u32 = 0x7000_0080;
pub const SHT_NULL: u32 = 0;
pub const SHT_PROGBITS: u32 = 1;
pub const SHT_SYMTAB: u32 = 2;
pub const SHT_STRTAB: u32 = 3;
pub const SHT_NOBITS: u32 = 8;
pub const SHT_REL: u32 = 9;
pub const SHT_IOPMOD: u32 = 0x7000_0080;

pub const PF_X: u32 = 1;
pub const PF_W: u32 = 2;
pub const PF_R: u32 = 4;

pub const SHF_WRITE: u32 = 0x1;
pub const SHF_ALLOC: u32 = 0x2;
pub const SHF_EXECINSTR: u32 = 0x4;
pub const SHF_INFO_LINK: u32 = 0x40;

/// MIPS ELF32 relocation types relevant to IOP relocatable binaries.
pub const R_MIPS_NONE: u8 = 0;
pub const R_MIPS_16: u8 = 1;
pub const R_MIPS_32: u8 = 2;
pub const R_MIPS_26: u8 = 4;
pub const R_MIPS_HI16: u8 = 5;
pub const R_MIPS_LO16: u8 = 6;
pub const R_MIPS_GPREL16: u8 = 7;
pub const R_MIPS_LITERAL: u8 = 8;
pub const R_MIPS_PC16: u8 = 10;

pub const IOP_IMPORT_MAGIC: u32 = 0x41E0_0000;
pub const IOP_EXPORT_MAGIC: u32 = 0x41C0_0000;
pub const IOP_NO_MOD_ID: u32 = 0xFFFF_FFFF;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IrxError {
    InvalidElfHeader,
    UnsupportedElf(String),
    MissingSection(&'static str),
    NonZeroBaseAddress(u32),
    MissingRelocations,
    UnsupportedRelocation { offset: u32, r_type: u8 },
    UnpairedHi16 { offset: u32 },
    SplitHi16Hazard { hi_offset: u32, lo_a: u32, lo_b: u32 },
    RelocOutOfBounds { offset: u32, section_size: u32 },
    NonZeroRelocSymbol { offset: u32, sym: u32 },
    InvalidIopMod(&'static str),
    IllegalMips1Instruction { vaddr: u32, word: u32, reason: &'static str },
    RelocationDryRunOverflow { offset: u32, r_type: u8 },
    TruncatedFile,
}

impl fmt::Display for IrxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidElfHeader => write!(f, "invalid ELF32 header or magic"),
            Self::UnsupportedElf(msg) => write!(f, "unsupported ELF format: {msg}"),
            Self::MissingSection(s) => write!(f, "missing required section '{s}'"),
            Self::NonZeroBaseAddress(addr) => {
                write!(f, "IOP input ELF must be linked at base 0x00000000, found 0x{addr:08X}")
            }
            Self::MissingRelocations => {
                write!(f, "input ELF has no SHT_REL sections (link with --emit-relocs)")
            }
            Self::UnsupportedRelocation { offset, r_type } => {
                write!(f, "unsupported MIPS relocation type {r_type} at 0x{offset:08X}")
            }
            Self::UnpairedHi16 { offset } => {
                write!(f, "R_MIPS_HI16 at 0x{offset:08X} has no matching R_MIPS_LO16")
            }
            Self::SplitHi16Hazard { hi_offset, lo_a, lo_b } => write!(
                f,
                "R_MIPS_HI16 at 0x{hi_offset:08X} is shared by distinct LO16 offsets (0x{lo_a:08X}, 0x{lo_b:08X})"
            ),
            Self::RelocOutOfBounds { offset, section_size } => write!(
                f,
                "relocation offset 0x{offset:08X} exceeds section size 0x{section_size:08X}"
            ),
            Self::NonZeroRelocSymbol { offset, sym } => {
                write!(f, "IRX relocation at 0x{offset:08X} has non-zero symbol index {sym}")
            }
            Self::InvalidIopMod(reason) => write!(f, "invalid .iopmod header: {reason}"),
            Self::IllegalMips1Instruction { vaddr, word, reason } => write!(
                f,
                "illegal non-MIPS1 instruction 0x{word:08X} at 0x{vaddr:08X}: {reason}"
            ),
            Self::RelocationDryRunOverflow { offset, r_type } => write!(
                f,
                "relocation dry-run overflow for type {r_type} at 0x{offset:08X}"
            ),
            Self::TruncatedFile => write!(f, "unexpected end of ELF/IRX binary"),
        }
    }
}

impl std::error::Error for IrxError {}

/// Decoded contents of the `.iopmod` section (`PT_IOPMOD = 0x7000_0080`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IopModHeader {
    pub mod_id_ptr: u32,
    pub entry: u32,
    pub gp: u32,
    pub text_size: u32,
    pub data_size: u32,
    pub bss_size: u32,
    pub version_bcd: u16,
    pub name: String,
}

impl IopModHeader {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(27 + self.name.len());
        out.extend_from_slice(&self.mod_id_ptr.to_le_bytes());
        out.extend_from_slice(&self.entry.to_le_bytes());
        out.extend_from_slice(&self.gp.to_le_bytes());
        out.extend_from_slice(&self.text_size.to_le_bytes());
        out.extend_from_slice(&self.data_size.to_le_bytes());
        out.extend_from_slice(&self.bss_size.to_le_bytes());
        out.extend_from_slice(&self.version_bcd.to_le_bytes());
        out.extend_from_slice(self.name.as_bytes());
        out.push(0);
        out
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, IrxError> {
        if bytes.len() < 27 {
            return Err(IrxError::InvalidIopMod("section shorter than 27 bytes"));
        }
        let rd32 = |off: usize| -> u32 {
            u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
        };
        let version_bcd = u16::from_le_bytes([bytes[24], bytes[25]]);
        let name_tail = &bytes[26..];
        let nul = name_tail
            .iter()
            .position(|&b| b == 0)
            .ok_or(IrxError::InvalidIopMod("module name missing NUL terminator"))?;
        let name = String::from_utf8_lossy(&name_tail[..nul]).into_owned();
        Ok(Self {
            mod_id_ptr: rd32(0),
            entry: rd32(4),
            gp: rd32(8),
            text_size: rd32(12),
            data_size: rd32(16),
            bss_size: rd32(20),
            version_bcd,
            name,
        })
    }
}

#[inline]
pub(crate) fn read_u16_le(data: &[u8], off: usize) -> Result<u16, IrxError> {
    let s = data.get(off..off + 2).ok_or(IrxError::TruncatedFile)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

#[inline]
pub(crate) fn read_u32_le(data: &[u8], off: usize) -> Result<u32, IrxError> {
    let s = data.get(off..off + 4).ok_or(IrxError::TruncatedFile)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
pub(crate) fn align_up(v: usize, align: usize) -> usize {
    if align <= 1 {
        return v;
    }
    (v + align - 1) & !(align - 1)
}
