//! In-place 1-to-1 R5900 COP1 binary legalizer pass for LLVM `mips2 +single-float` ELFs.
//!
//! Rewrites standard MIPS II COP1.S opcodes absent on R5900 silicon into their exact R5900
//! hardware equivalents without altering instruction count, branch offsets, or performance:
//! - `TRUNC.W.S` (`0x0D`) -> `CVT.W.S` (`0x24`) (R5900 `CVT.W.S` always truncates toward zero)
//! - `C.UN/UEQ/ULT/ULE.S` & signaling variants (`0x30..=0x3F`, FCC0) -> `C.F/EQ/LT/LE.S` (`funct & 0x36`)
//! - `SQRT.S fd, fs` (`0x04`, `ft == 0 && fs != 0`) -> R5900 `SQRT.S fd, ft` (`ft = fs, fs = 0`)

use crate::decoder::{funct, opcode, rs, rt};
use crate::elf32::{parse_mips_elf32, CheckError};

const OP_COP1: u32 = 0x11;
const COP1_FMT_S: u32 = 16;
const FUNCT_SQRT_S: u32 = 0x04;
const FUNCT_TRUNC_W_S: u32 = 0x0D;
const FUNCT_CVT_W_S: u32 = 0x24;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LegalizeStats {
    pub trunc_rewritten: usize,
    pub compares_rewritten: usize,
    pub sqrt_rewritten: usize,
}

impl LegalizeStats {
    pub const fn total(&self) -> usize {
        self.trunc_rewritten + self.compares_rewritten + self.sqrt_rewritten
    }
}

/// Legalizes a single MIPS II COP1.S word into R5900 COP1.S if a 1-to-1 equivalent exists.
#[inline]
fn legalize_word(word: u32, stats: &mut LegalizeStats) -> u32 {
    if opcode(word) != OP_COP1 || rs(word) != COP1_FMT_S {
        return word;
    }
    let f = funct(word);
    if f == FUNCT_SQRT_S {
        let ft = rt(word);
        let fs = (word >> 11) & 0x1F;
        if ft == 0 && fs != 0 {
            stats.sqrt_rewritten += 1;
            return (word & !(0x1F << 11)) | (fs << 16);
        }
    }
    if f == FUNCT_TRUNC_W_S {
        stats.trunc_rewritten += 1;
        return (word & !0x3F) | FUNCT_CVT_W_S;
    }
    if (0x30..=0x3F).contains(&f) && (word & 0x07C0) == 0 {
        let r5900_f = f & 0x36;
        if r5900_f != f {
            stats.compares_rewritten += 1;
            return (word & !0x3F) | r5900_f;
        }
    }
    word
}

/// Rewrites non-R5900 MIPS II COP1.S opcodes in executable sections/segments in-place.
///
/// Refuses to patch stripped ELFs whose only executable segment is also writable (`PF_X | PF_W`,
/// e.g. `--nmagic` merged text+data), preventing silent corruption of `.rodata`/`.data`/`.rpak`.
pub fn legalize_r5900_elf_in_place(data: &mut [u8]) -> Result<LegalizeStats, CheckError> {
    let ranges: Vec<(usize, usize)> = {
        let elf = parse_mips_elf32(data)?;
        if !elf.has_exec_sections && elf.exec_segments.iter().any(|seg| seg.writable) {
            return Err(CheckError::StrippedWritableExecSegment);
        }
        elf.exec_segments
            .iter()
            .map(|seg| (seg.file_offset, seg.file_offset + seg.bytes.len()))
            .collect()
    };

    let mut stats = LegalizeStats::default();
    for (start, end) in ranges {
        for chunk in data[start..end].as_chunks_mut::<4>().0 {
            let word = u32::from_le_bytes(*chunk);
            let patched = legalize_word(word, &mut stats);
            if patched != word {
                *chunk = patched.to_le_bytes();
            }
        }
    }
    Ok(stats)
}
