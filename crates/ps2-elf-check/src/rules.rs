use std::fmt;

use crate::decoder;
use crate::elf32::{parse_mips_elf32, CheckError, ExecSegment};

pub const EE_USER_RAM_START: u32 = 0x0010_0000;
pub const EE_USER_RAM_END: u32 = 0x0200_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Violation {
    InvalidEntryPoint {
        entry: u32,
    },
    SegmentOutsideEeRam {
        vaddr: u32,
        memsz: u32,
    },
    MissingExecutableSegment,
    ForbiddenAtomic {
        addr: u32,
        word: u32,
    },
    ForbiddenDoubleFloat {
        addr: u32,
        word: u32,
    },
    UnsupportedR5900Cop1 {
        addr: u32,
        word: u32,
    },
    ForbiddenMips32Collision {
        addr: u32,
        word: u32,
    },
    ForbiddenR5900Insn {
        addr: u32,
        word: u32,
        mnemonic: &'static str,
    },
    R5900ShortLoopBug {
        loop_start: u32,
        branch_addr: u32,
        insn_count: usize,
    },
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEntryPoint { entry } => write!(
                f,
                "entry point 0x{entry:08X} outside valid EE User RAM [0x{EE_USER_RAM_START:08X}, 0x{EE_USER_RAM_END:08X}) or unaligned"
            ),
            Self::SegmentOutsideEeRam { vaddr, memsz } => write!(
                f,
                "PT_LOAD segment 0x{vaddr:08X} (size 0x{memsz:X}) lies outside EE User RAM [0x{EE_USER_RAM_START:08X}, 0x{EE_USER_RAM_END:08X})"
            ),
            Self::MissingExecutableSegment => write!(f, "no executable PT_LOAD segment found"),
            Self::ForbiddenAtomic { addr, word } => write!(
                f,
                "0x{addr:08X}: forbidden MIPS LL/SC atomic instruction (0x{word:08X}) unsupported on R5900"
            ),
            Self::ForbiddenDoubleFloat { addr, word } => write!(
                f,
                "0x{addr:08X}: forbidden COP1 double-precision / LDC1 / SDC1 instruction (0x{word:08X}) unsupported on R5900"
            ),
            Self::UnsupportedR5900Cop1 { addr, word } => write!(
                f,
                "0x{addr:08X}: unsupported R5900 COP1 instruction (0x{word:08X}); run R5900 legalizer pass"
            ),
            Self::ForbiddenMips32Collision { addr, word } => write!(
                f,
                "0x{addr:08X}: MIPS32 SPECIAL2/SPECIAL3 opcode (0x{word:08X}) collides with R5900 MMI or is unimplemented"
            ),
            Self::ForbiddenR5900Insn {
                addr,
                word,
                mnemonic,
            } => write!(
                f,
                "0x{addr:08X}: forbidden {mnemonic} instruction (0x{word:08X}) unsupported on R5900 silicon"
            ),
            Self::R5900ShortLoopBug {
                loop_start,
                branch_addr,
                insn_count,
            } => write!(
                f,
                "0x{branch_addr:08X}: R5900 short-loop silicon erratum (loop 0x{loop_start:08X}..=delay slot is {insn_count} insns <= 6 with non-NOP delay slot)"
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerificationReport {
    pub entry_point: u32,
    pub instructions_scanned: usize,
    pub single_float_insns: usize,
    pub short_loops_with_nop_delay: usize,
    pub violations: Vec<Violation>,
}

impl VerificationReport {
    pub fn is_clean(&self) -> bool {
        self.violations.is_empty()
    }
}

fn scan_segment(segment: &ExecSegment<'_>, report: &mut VerificationReport) {
    let words: Vec<u32> = segment
        .bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect();

    report.instructions_scanned += words.len();

    for (idx, &word) in words.iter().enumerate() {
        let addr = segment.vaddr.wrapping_add((idx as u32) * 4);

        if decoder::is_forbidden_atomic(word) {
            report.violations.push(Violation::ForbiddenAtomic { addr, word });
        }
        if decoder::is_forbidden_double_float(word) {
            report
                .violations
                .push(Violation::ForbiddenDoubleFloat { addr, word });
        }
        if decoder::is_unsupported_r5900_cop1(word) {
            report
                .violations
                .push(Violation::UnsupportedR5900Cop1 { addr, word });
        }
        if decoder::is_forbidden_mips32_collision(word) {
            report
                .violations
                .push(Violation::ForbiddenMips32Collision { addr, word });
        }
        if let Some(mnemonic) = decoder::forbidden_r5900_extended_mnemonic(word) {
            report.violations.push(Violation::ForbiddenR5900Insn {
                addr,
                word,
                mnemonic,
            });
        }
        if decoder::is_single_float_op(word) {
            report.single_float_insns += 1;
        }

        if let Some(offset) = decoder::conditional_branch_offset_insns(word) {
            let target_signed = (idx as isize) + 1 + (offset as isize);
            if target_signed >= 0 && (target_signed as usize) <= idx && idx + 1 < words.len() {
                let target_idx = target_signed as usize;
                let insn_count = (idx + 2) - target_idx;
                if insn_count <= 6 {
                    let has_inner_branch = words[target_idx..idx]
                        .iter()
                        .any(|&w| decoder::is_any_branch_or_jump(w));
                    if !has_inner_branch {
                        let delay_word = words[idx + 1];
                        if decoder::is_nop(delay_word) {
                            report.short_loops_with_nop_delay += 1;
                        } else {
                            let loop_start =
                                segment.vaddr.wrapping_add((target_idx as u32) * 4);
                            report.violations.push(Violation::R5900ShortLoopBug {
                                loop_start,
                                branch_addr: addr,
                                insn_count,
                            });
                        }
                    }
                }
            }
        }
    }
}

pub fn verify_elf_bytes(data: &[u8]) -> Result<VerificationReport, CheckError> {
    let elf = parse_mips_elf32(data)?;
    let mut report = VerificationReport {
        entry_point: elf.entry_point,
        instructions_scanned: 0,
        single_float_insns: 0,
        short_loops_with_nop_delay: 0,
        violations: Vec::new(),
    };

    let entry_in_exec = elf.exec_segments.iter().any(|seg| {
        let start = seg.vaddr as u64;
        let end = start + seg.bytes.len() as u64;
        let e = elf.entry_point as u64;
        e >= start && e < end
    });
    if elf.entry_point < EE_USER_RAM_START
        || elf.entry_point >= EE_USER_RAM_END
        || (elf.entry_point & 3) != 0
        || (!elf.exec_segments.is_empty() && !entry_in_exec)
    {
        report.violations.push(Violation::InvalidEntryPoint {
            entry: elf.entry_point,
        });
    }

    for seg in &elf.load_segments {
        let end = seg.vaddr.checked_add(seg.memsz);
        let in_ram = seg.vaddr >= EE_USER_RAM_START
            && end.is_some_and(|e| e <= EE_USER_RAM_END);
        if !in_ram {
            report.violations.push(Violation::SegmentOutsideEeRam {
                vaddr: seg.vaddr,
                memsz: seg.memsz,
            });
        }
    }

    if elf.exec_segments.is_empty() {
        report.violations.push(Violation::MissingExecutableSegment);
        return Ok(report);
    }

    for segment in &elf.exec_segments {
        scan_segment(segment, &mut report);
    }

    Ok(report)
}
