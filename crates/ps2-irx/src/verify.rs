//! Independent `.irx` binary validator: checks ELF/IOPMOD structure, MIPS I ISA legality,
//! relocation invariants, import/export table counts, and runs a relocation dry-run.

use crate::format::{
    read_u16_le, read_u32_le, ELFCLASS32, ELFDATA2LSB, ELF_MAGIC, EM_MIPS, ET_IOP_IRX,
    IOP_EXPORT_MAGIC, IOP_IMPORT_MAGIC, IopModHeader, IrxError, PT_IOPMOD, PT_LOAD, SHT_NOBITS,
    SHT_PROGBITS, SHT_REL, SHF_EXECINSTR,
};
use crate::reloc::{parse_raw_relocs, simulate_relocation_dry_run, IrxReloc};

/// Verification summary produced by [`verify_irx_bytes`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrxVerifyReport {
    pub header: IopModHeader,
    pub total_bytes: usize,
    pub instruction_count: usize,
    pub reloc_count: usize,
    pub import_tables: usize,
    pub export_tables: usize,
}

/// Validates that a single 32-bit instruction word is legal on the MIPS I R3000A IOP core.
pub fn check_mips1_instruction(vaddr: u32, word: u32) -> Result<(), IrxError> {
    let op = word >> 26;
    match op {
        // SPECIAL: check disallowed MIPS II/III/R5900 funct codes.
        0x00 => {
            let funct = word & 0x3F;
            match funct {
                0x0F => {
                    return Err(IrxError::IllegalMips1Instruction {
                        vaddr,
                        word,
                        reason: "SYNC is MIPS II+, illegal on R3000A IOP",
                    });
                }
                0x14 | 0x16 | 0x17 | 0x1C..=0x1F | 0x2C..=0x2F | 0x38..=0x3F => {
                    return Err(IrxError::IllegalMips1Instruction {
                        vaddr,
                        word,
                        reason: "64-bit MIPS III/R5900 ALU instruction illegal on R3000A IOP",
                    });
                }
                0x0A | 0x0B => {
                    return Err(IrxError::IllegalMips1Instruction {
                        vaddr,
                        word,
                        reason: "MOVZ/MOVN (MIPS IV/R5900) illegal on R3000A IOP",
                    });
                }
                0x30..=0x36 => {
                    return Err(IrxError::IllegalMips1Instruction {
                        vaddr,
                        word,
                        reason: "trap instruction (MIPS II+) illegal on R3000A IOP",
                    });
                }
                _ => {}
            }
        }
        // REGIMM: only BLTZ (0x00), BGEZ (0x01), BLTZAL (0x10), BGEZAL (0x11) exist on MIPS I.
        0x01 => {
            let rt = (word >> 16) & 0x1F;
            if !matches!(rt, 0x00 | 0x01 | 0x10 | 0x11) {
                return Err(IrxError::IllegalMips1Instruction {
                    vaddr,
                    word,
                    reason: "REGIMM branch-likely/trap/R5900 op illegal on R3000A IOP",
                });
            }
        }
        // Branch-likely (MIPS II+)
        0x14..=0x17 => {
            return Err(IrxError::IllegalMips1Instruction {
                vaddr,
                word,
                reason: "branch-likely instruction (MIPS II+) illegal on R3000A IOP",
            });
        }
        // COP1 / COP1X (FPU does not exist on IOP!)
        0x11 | 0x13 | 0x31 | 0x35 | 0x39 | 0x3D => {
            return Err(IrxError::IllegalMips1Instruction {
                vaddr,
                word,
                reason: "floating-point COP1/COP1X instruction illegal on R3000A IOP",
            });
        }
        // MMI / SPECIAL2 / SPECIAL3 (R5900 / MIPS32 only)
        0x1C | 0x1F => {
            return Err(IrxError::IllegalMips1Instruction {
                vaddr,
                word,
                reason: "SPECIAL2/SPECIAL3/MMI instruction illegal on R3000A IOP",
            });
        }
        // CACHE (MIPS III+) and PREF (MIPS IV / R5900)
        0x2F | 0x33 => {
            return Err(IrxError::IllegalMips1Instruction {
                vaddr,
                word,
                reason: "CACHE/PREF instruction (MIPS III/IV+) illegal on R3000A IOP",
            });
        }
        // LL / SC / LLD / SCD / 64-bit loads/stores
        0x18 | 0x19 | 0x1A | 0x1B | 0x27 | 0x2C | 0x2D | 0x30 | 0x34 | 0x37 | 0x38 | 0x3C | 0x3F => {
            return Err(IrxError::IllegalMips1Instruction {
                vaddr,
                word,
                reason: "LL/SC or 64-bit memory op illegal on R3000A IOP",
            });
        }
        _ => {}
    }
    Ok(())
}

/// Counts IOP import (`0x41E0_0000`) and export (`0x41C0_0000`) tables inside the loaded image
/// and returns byte ranges occupied by those data headers so the MIPS I code scanner skips them.
fn scan_descriptor_ranges(load_image: &[u8]) -> (usize, usize, Vec<(usize, usize)>) {
    let mut imports = 0usize;
    let mut exports = 0usize;
    let mut ranges = Vec::new();
    let mut pos = 0usize;
    while pos + 20 <= load_image.len() {
        let word = u32::from_le_bytes([
            load_image[pos],
            load_image[pos + 1],
            load_image[pos + 2],
            load_image[pos + 3],
        ]);
        if word == IOP_IMPORT_MAGIC {
            // 20-byte header + N * 8-byte stubs + 8-byte zero terminator.
            let mut end = pos + 20;
            while end + 8 <= load_image.len() {
                let w0 = u32::from_le_bytes([
                    load_image[end],
                    load_image[end + 1],
                    load_image[end + 2],
                    load_image[end + 3],
                ]);
                let w1 = u32::from_le_bytes([
                    load_image[end + 4],
                    load_image[end + 5],
                    load_image[end + 6],
                    load_image[end + 7],
                ]);
                end += 8;
                if w0 == 0 && w1 == 0 {
                    break;
                }
            }
            imports += 1;
            ranges.push((pos, end));
            pos = end;
            continue;
        }
        if word == IOP_EXPORT_MAGIC {
            let mut end = pos + 20;
            while end + 4 <= load_image.len() {
                let ptr = u32::from_le_bytes([
                    load_image[end],
                    load_image[end + 1],
                    load_image[end + 2],
                    load_image[end + 3],
                ]);
                end += 4;
                if ptr == 0 {
                    break;
                }
            }
            exports += 1;
            ranges.push((pos, end));
            pos = end;
            continue;
        }
        pos += 4;
    }
    (imports, exports, ranges)
}

/// Thoroughly verifies an `.irx` binary against PlayStation 2 IOP loader and R3000A CPU rules.
pub fn verify_irx_bytes(data: &[u8]) -> Result<IrxVerifyReport, IrxError> {
    if data.len() < 52 || data[0..4] != ELF_MAGIC {
        return Err(IrxError::InvalidElfHeader);
    }
    if data[4] != ELFCLASS32 || data[5] != ELFDATA2LSB {
        return Err(IrxError::UnsupportedElf("expected ELF32 little-endian".into()));
    }
    let e_type = read_u16_le(data, 16)?;
    let e_machine = read_u16_le(data, 18)?;
    if e_type != ET_IOP_IRX {
        return Err(IrxError::UnsupportedElf(format!(
            "expected ET_IOP_IRX (0xFF80), got 0x{e_type:04X}"
        )));
    }
    if e_machine != EM_MIPS {
        return Err(IrxError::UnsupportedElf(format!("expected EM_MIPS, got {e_machine}")));
    }

    let e_entry = read_u32_le(data, 24)?;
    let phoff = read_u32_le(data, 28)? as usize;
    let shoff = read_u32_le(data, 32)? as usize;
    let phentsize = read_u16_le(data, 42)? as usize;
    let phnum = read_u16_le(data, 44)? as usize;
    let shentsize = read_u16_le(data, 46)? as usize;
    let shnum = read_u16_le(data, 48)? as usize;

    let mut iopmod: Option<IopModHeader> = None;
    let mut load_slice: Option<&[u8]> = None;
    let mut load_memsz: u32 = 0;

    for i in 0..phnum {
        let base = i
            .checked_mul(phentsize)
            .and_then(|off| phoff.checked_add(off))
            .ok_or(IrxError::TruncatedFile)?;
        let p_type = read_u32_le(data, base)?;
        let p_offset = read_u32_le(data, base + 4)? as usize;
        let p_vaddr = read_u32_le(data, base + 8)?;
        let p_filesz = read_u32_le(data, base + 16)? as usize;
        let p_memsz = read_u32_le(data, base + 20)?;
        let p_end = p_offset.checked_add(p_filesz).ok_or(IrxError::TruncatedFile)?;
        if p_type == PT_IOPMOD {
            let slice = data.get(p_offset..p_end).ok_or(IrxError::TruncatedFile)?;
            iopmod = Some(IopModHeader::parse(slice)?);
        } else if p_type == PT_LOAD {
            if p_vaddr != 0 {
                return Err(IrxError::NonZeroBaseAddress(p_vaddr));
            }
            load_memsz = p_memsz;
            load_slice = Some(data.get(p_offset..p_end).ok_or(IrxError::TruncatedFile)?);
        }
    }

    let header = iopmod.ok_or(IrxError::InvalidIopMod("missing PT_IOPMOD program header"))?;
    let load_image = load_slice.ok_or(IrxError::MissingSection("PT_LOAD"))?;
    if header.entry != e_entry {
        return Err(IrxError::InvalidIopMod("iopmod.entry != ELF e_entry"));
    }
    if header.entry >= header.text_size {
        return Err(IrxError::InvalidIopMod("entry point lies outside .text"));
    }
    if header.text_size.saturating_add(header.data_size) != load_image.len() as u32 {
        return Err(IrxError::InvalidIopMod("text_size + data_size != PT_LOAD.p_filesz"));
    }
    if header
        .text_size
        .saturating_add(header.data_size)
        .saturating_add(header.bss_size)
        != load_memsz
    {
        return Err(IrxError::InvalidIopMod(
            "text_size + data_size + bss_size != PT_LOAD.p_memsz",
        ));
    }

    let (import_tables, export_tables, skip_ranges) = scan_descriptor_ranges(load_image);

    let mut all_relocs = Vec::new();
    let mut instruction_count = 0usize;

    for i in 0..shnum {
        let base = i
            .checked_mul(shentsize)
            .and_then(|off| shoff.checked_add(off))
            .ok_or(IrxError::TruncatedFile)?;
        let sh_type = read_u32_le(data, base + 4)?;
        let sh_flags = read_u32_le(data, base + 8)?;
        let sh_addr = read_u32_le(data, base + 12)?;
        let sh_offset = read_u32_le(data, base + 16)? as usize;
        let sh_size = read_u32_le(data, base + 20)? as usize;

        if sh_type == SHT_PROGBITS && (sh_flags & SHF_EXECINSTR) != 0 && sh_size > 0 {
            let sh_end = sh_offset.checked_add(sh_size).ok_or(IrxError::TruncatedFile)?;
            let code = data.get(sh_offset..sh_end).ok_or(IrxError::TruncatedFile)?;
            let mut off = 0usize;
            while off + 4 <= code.len() {
                let img_off = (sh_addr as usize)
                    .checked_add(off)
                    .ok_or(IrxError::TruncatedFile)?;
                let inside_table = skip_ranges
                    .iter()
                    .any(|&(start, end)| img_off >= start && img_off < end);
                if !inside_table {
                    let word = read_u32_le(code, off)?;
                    check_mips1_instruction(img_off as u32, word)?;
                    instruction_count += 1;
                }
                off += 4;
            }
        } else if sh_type == SHT_NOBITS && sh_size > 0 {
            if sh_addr.checked_add(sh_size as u32).is_none_or(|e| e > load_memsz) {
                return Err(IrxError::InvalidIopMod(".bss exceeds PT_LOAD.p_memsz"));
            }
        } else if sh_type == SHT_REL && sh_size > 0 {
            let sh_end = sh_offset.checked_add(sh_size).ok_or(IrxError::TruncatedFile)?;
            let rel_bytes = data.get(sh_offset..sh_end).ok_or(IrxError::TruncatedFile)?;
            for raw in parse_raw_relocs(rel_bytes)? {
                if raw.sym != 0 {
                    return Err(IrxError::NonZeroRelocSymbol {
                        offset: raw.offset,
                        sym: raw.sym,
                    });
                }
                all_relocs.push(IrxReloc {
                    offset: raw.offset,
                    r_type: raw.r_type,
                });
            }
        }
    }

    // Dry-run relocation to two tricky non-64KB-aligned IOP addresses (including sign-carry boundary).
    simulate_relocation_dry_run(load_image, &all_relocs, 0x0008_7300)?;
    simulate_relocation_dry_run(load_image, &all_relocs, 0x0012_7FF0)?;

    Ok(IrxVerifyReport {
        header,
        total_bytes: data.len(),
        instruction_count,
        reloc_count: all_relocs.len(),
        import_tables,
        export_tables,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_mips1_instructions_and_accepts_mips1() {
        assert!(check_mips1_instruction(0, 0x0000_0000).is_ok()); // NOP
        assert!(check_mips1_instruction(4, 0x03E0_0008).is_ok()); // JR $ra
        assert!(check_mips1_instruction(8, 0x2402_0001).is_ok()); // ADDIU $v0, $zero, 1
        assert!(check_mips1_instruction(12, 0x0000_000F).is_err()); // SYNC (MIPS II)
        assert!(check_mips1_instruction(16, 0xC002_0000).is_err()); // LL (MIPS II)
        assert!(check_mips1_instruction(20, 0x4600_0000).is_err()); // COP1 FPU
        assert!(check_mips1_instruction(24, 0x7000_0000).is_err()); // MMI / SPECIAL2
        assert!(check_mips1_instruction(28, 0x0402_0001).is_err()); // BLTZL (REGIMM branch-likely)
        assert!(check_mips1_instruction(32, 0x0408_0000).is_err()); // TGEI (REGIMM trap)
        assert!(check_mips1_instruction(36, 0xBC00_0000).is_err()); // CACHE (MIPS III)
        assert!(check_mips1_instruction(40, 0xCC00_0000).is_err()); // PREF (MIPS IV)
        assert!(check_mips1_instruction(44, 0x7C00_0000).is_err()); // SPECIAL3 (MIPS32r2)
        assert!(check_mips1_instruction(48, 0x0401_0001).is_ok()); // BGEZ (valid MIPS I REGIMM)
    }
}
