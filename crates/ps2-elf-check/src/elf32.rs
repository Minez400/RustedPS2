use std::fmt;

pub const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
pub const ELFCLASS32: u8 = 1;
pub const ELFDATA2LSB: u8 = 1;
pub const ET_EXEC: u16 = 2;
pub const EM_MIPS: u16 = 8;
pub const PT_LOAD: u32 = 1;
pub const PF_X: u32 = 0x1;
pub const PF_W: u32 = 0x2;
pub const SHT_PROGBITS: u32 = 1;
pub const SHF_WRITE: u32 = 0x1;
pub const SHF_EXECINSTR: u32 = 0x4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckError {
    InvalidElfHeader,
    UnsupportedElfClass(u8),
    UnsupportedEndianness(u8),
    UnsupportedElfType(u16),
    UnsupportedMachine(u16),
    TruncatedProgramHeader,
    SegmentOutOfBounds,
    UnalignedCodeSegment { vaddr: u32, size: u32 },
    StrippedWritableExecSegment,
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidElfHeader => write!(f, "invalid ELF32 header or magic"),
            Self::UnsupportedElfClass(c) => write!(f, "expected ELF32 (class 1), found class {c}"),
            Self::UnsupportedEndianness(e) => {
                write!(f, "expected little-endian ELF (1), found {e}")
            }
            Self::UnsupportedElfType(t) => {
                write!(f, "expected ET_EXEC (2), found ELF type {t}")
            }
            Self::UnsupportedMachine(m) => write!(f, "expected EM_MIPS (8), found machine {m}"),
            Self::TruncatedProgramHeader => write!(f, "ELF program header table is truncated"),
            Self::SegmentOutOfBounds => write!(f, "ELF PT_LOAD segment exceeds file bounds"),
            Self::UnalignedCodeSegment { vaddr, size } => write!(
                f,
                "executable segment at 0x{vaddr:08X} (size {size}) is not 4-byte aligned"
            ),
            Self::StrippedWritableExecSegment => write!(
                f,
                "refusing to patch stripped ELF with writable PF_X segment (section headers required to avoid corrupting .data/.rodata/.rpak)"
            ),
        }
    }
}

impl std::error::Error for CheckError {}

#[derive(Clone, Debug)]
pub struct LoadSegment {
    pub vaddr: u32,
    pub memsz: u32,
}

#[derive(Clone, Debug)]
pub struct ExecSegment<'a> {
    pub vaddr: u32,
    pub file_offset: usize,
    pub writable: bool,
    pub bytes: &'a [u8],
}

#[derive(Clone, Debug)]
pub struct ParsedElf<'a> {
    pub entry_point: u32,
    pub has_exec_sections: bool,
    pub load_segments: Vec<LoadSegment>,
    pub exec_segments: Vec<ExecSegment<'a>>,
}

fn read_u16(data: &[u8], off: usize) -> Result<u16, CheckError> {
    let end = off
        .checked_add(2)
        .ok_or(CheckError::TruncatedProgramHeader)?;
    let slice = data
        .get(off..end)
        .ok_or(CheckError::TruncatedProgramHeader)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(data: &[u8], off: usize) -> Result<u32, CheckError> {
    let end = off
        .checked_add(4)
        .ok_or(CheckError::TruncatedProgramHeader)?;
    let slice = data
        .get(off..end)
        .ok_or(CheckError::TruncatedProgramHeader)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn field_off(base: usize, delta: usize) -> Result<usize, CheckError> {
    base.checked_add(delta)
        .ok_or(CheckError::TruncatedProgramHeader)
}

pub fn parse_mips_elf32(data: &[u8]) -> Result<ParsedElf<'_>, CheckError> {
    if data.len() < 52 || data[0..4] != ELF_MAGIC {
        return Err(CheckError::InvalidElfHeader);
    }
    if data[4] != ELFCLASS32 {
        return Err(CheckError::UnsupportedElfClass(data[4]));
    }
    if data[5] != ELFDATA2LSB {
        return Err(CheckError::UnsupportedEndianness(data[5]));
    }
    let elf_type = read_u16(data, 16)?;
    if elf_type != ET_EXEC {
        return Err(CheckError::UnsupportedElfType(elf_type));
    }
    let machine = read_u16(data, 18)?;
    if machine != EM_MIPS {
        return Err(CheckError::UnsupportedMachine(machine));
    }

    let entry_point = read_u32(data, 24)?;
    let phoff = read_u32(data, 28)? as usize;
    let shoff = read_u32(data, 32)? as usize;
    let phentsize = read_u16(data, 42)? as usize;
    let phnum = read_u16(data, 44)? as usize;
    let shentsize = read_u16(data, 46)? as usize;
    let shnum = read_u16(data, 48)? as usize;

    if phentsize < 32 && phnum > 0 {
        return Err(CheckError::TruncatedProgramHeader);
    }

    let mut load_segments = Vec::new();
    let mut pt_exec_segments = Vec::new();
    for i in 0..phnum {
        let off = phoff
            .checked_add(i.checked_mul(phentsize).ok_or(CheckError::TruncatedProgramHeader)?)
            .ok_or(CheckError::TruncatedProgramHeader)?;
        let p_type = read_u32(data, off)?;
        let p_offset = read_u32(data, field_off(off, 4)?)? as usize;
        let p_vaddr = read_u32(data, field_off(off, 8)?)?;
        let p_filesz = read_u32(data, field_off(off, 16)?)? as usize;
        let p_memsz = read_u32(data, field_off(off, 20)?)?;
        let p_flags = read_u32(data, field_off(off, 24)?)?;

        if p_type == PT_LOAD && p_memsz > 0 {
            load_segments.push(LoadSegment {
                vaddr: p_vaddr,
                memsz: p_memsz,
            });
        }

        if p_type == PT_LOAD && (p_flags & PF_X) != 0 && p_filesz > 0 {
            let end = p_offset
                .checked_add(p_filesz)
                .ok_or(CheckError::SegmentOutOfBounds)?;
            let bytes = data
                .get(p_offset..end)
                .ok_or(CheckError::SegmentOutOfBounds)?;
            pt_exec_segments.push(ExecSegment {
                vaddr: p_vaddr,
                file_offset: p_offset,
                writable: (p_flags & PF_W) != 0,
                bytes,
            });
        }
    }

    // Prefer executable ELF sections (`SHT_PROGBITS && SHF_EXECINSTR`) over `PT_LOAD && PF_X`
    // because `--nmagic` merges `.text`, `.rodata`, `.data`, and embedded `.rpak`/`.irx` payloads
    // into a single `PF_X` segment. Scanning/patching non-code sections would corrupt data.
    let mut exec_segments = Vec::new();
    let has_exec_sections = if shnum > 0 && shoff > 0 && shentsize >= 40 {
        for i in 0..shnum {
            let off = shoff
                .checked_add(i.checked_mul(shentsize).ok_or(CheckError::TruncatedProgramHeader)?)
                .ok_or(CheckError::TruncatedProgramHeader)?;
            let sh_type = read_u32(data, field_off(off, 4)?)?;
            let sh_flags = read_u32(data, field_off(off, 8)?)?;
            let sh_addr = read_u32(data, field_off(off, 12)?)?;
            let sh_offset = read_u32(data, field_off(off, 16)?)? as usize;
            let sh_size = read_u32(data, field_off(off, 20)?)? as usize;

            if sh_type == SHT_PROGBITS && (sh_flags & SHF_EXECINSTR) != 0 && sh_size > 0 {
                if (sh_addr & 3) != 0 || (sh_size & 3) != 0 {
                    return Err(CheckError::UnalignedCodeSegment {
                        vaddr: sh_addr,
                        size: sh_size as u32,
                    });
                }
                let end = sh_offset
                    .checked_add(sh_size)
                    .ok_or(CheckError::SegmentOutOfBounds)?;
                let bytes = data
                    .get(sh_offset..end)
                    .ok_or(CheckError::SegmentOutOfBounds)?;
                exec_segments.push(ExecSegment {
                    vaddr: sh_addr,
                    file_offset: sh_offset,
                    writable: (sh_flags & SHF_WRITE) != 0,
                    bytes,
                });
            }
        }
        true
    } else {
        for seg in &pt_exec_segments {
            if (seg.vaddr & 3) != 0 || (seg.bytes.len() & 3) != 0 {
                return Err(CheckError::UnalignedCodeSegment {
                    vaddr: seg.vaddr,
                    size: seg.bytes.len() as u32,
                });
            }
        }
        exec_segments = pt_exec_segments;
        false
    };

    Ok(ParsedElf {
        entry_point,
        has_exec_sections,
        load_segments,
        exec_segments,
    })
}
