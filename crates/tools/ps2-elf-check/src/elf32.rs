use std::fmt;

pub const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
pub const ELFCLASS32: u8 = 1;
pub const ELFDATA2LSB: u8 = 1;
pub const EM_MIPS: u16 = 8;
pub const PT_LOAD: u32 = 1;
pub const PF_X: u32 = 0x1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckError {
    InvalidElfHeader,
    UnsupportedElfClass(u8),
    UnsupportedEndianness(u8),
    UnsupportedMachine(u16),
    TruncatedProgramHeader,
    SegmentOutOfBounds,
    UnalignedCodeSegment { vaddr: u32, size: u32 },
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidElfHeader => write!(f, "invalid ELF32 header or magic"),
            Self::UnsupportedElfClass(c) => write!(f, "expected ELF32 (class 1), found class {c}"),
            Self::UnsupportedEndianness(e) => {
                write!(f, "expected little-endian ELF (1), found {e}")
            }
            Self::UnsupportedMachine(m) => write!(f, "expected EM_MIPS (8), found machine {m}"),
            Self::TruncatedProgramHeader => write!(f, "ELF program header table is truncated"),
            Self::SegmentOutOfBounds => write!(f, "ELF PT_LOAD segment exceeds file bounds"),
            Self::UnalignedCodeSegment { vaddr, size } => write!(
                f,
                "executable segment at 0x{vaddr:08X} (size {size}) is not 4-byte aligned"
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
    pub bytes: &'a [u8],
}

#[derive(Clone, Debug)]
pub struct ParsedElf<'a> {
    pub entry_point: u32,
    pub load_segments: Vec<LoadSegment>,
    pub exec_segments: Vec<ExecSegment<'a>>,
}

fn read_u16(data: &[u8], off: usize) -> Result<u16, CheckError> {
    let slice = data
        .get(off..off + 2)
        .ok_or(CheckError::TruncatedProgramHeader)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(data: &[u8], off: usize) -> Result<u32, CheckError> {
    let slice = data
        .get(off..off + 4)
        .ok_or(CheckError::TruncatedProgramHeader)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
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
    let machine = read_u16(data, 18)?;
    if machine != EM_MIPS {
        return Err(CheckError::UnsupportedMachine(machine));
    }

    let entry_point = read_u32(data, 24)?;
    let phoff = read_u32(data, 28)? as usize;
    let phentsize = read_u16(data, 42)? as usize;
    let phnum = read_u16(data, 44)? as usize;

    if phentsize < 32 && phnum > 0 {
        return Err(CheckError::TruncatedProgramHeader);
    }

    let mut load_segments = Vec::new();
    let mut exec_segments = Vec::new();
    for i in 0..phnum {
        let off = phoff
            .checked_add(i.checked_mul(phentsize).ok_or(CheckError::TruncatedProgramHeader)?)
            .ok_or(CheckError::TruncatedProgramHeader)?;
        let p_type = read_u32(data, off)?;
        let p_offset = read_u32(data, off + 4)? as usize;
        let p_vaddr = read_u32(data, off + 8)?;
        let p_filesz = read_u32(data, off + 16)? as usize;
        let p_memsz = read_u32(data, off + 20)?;
        let p_flags = read_u32(data, off + 24)?;

        if p_type == PT_LOAD && p_memsz > 0 {
            load_segments.push(LoadSegment {
                vaddr: p_vaddr,
                memsz: p_memsz,
            });
        }

        if p_type == PT_LOAD && (p_flags & PF_X) != 0 && p_filesz > 0 {
            if (p_vaddr & 3) != 0 || (p_filesz & 3) != 0 {
                return Err(CheckError::UnalignedCodeSegment {
                    vaddr: p_vaddr,
                    size: p_filesz as u32,
                });
            }
            let end = p_offset
                .checked_add(p_filesz)
                .ok_or(CheckError::SegmentOutOfBounds)?;
            let bytes = data
                .get(p_offset..end)
                .ok_or(CheckError::SegmentOutOfBounds)?;
            exec_segments.push(ExecSegment {
                vaddr: p_vaddr,
                file_offset: p_offset,
                bytes,
            });
        }
    }

    Ok(ParsedElf {
        entry_point,
        load_segments,
        exec_segments,
    })
}
