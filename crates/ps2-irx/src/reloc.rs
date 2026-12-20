//! MIPS ELF32 relocation filtering, `HI16`/`LO16` pairing, and runtime dry-run validation.

use crate::format::{
    read_u32_le, IrxError, R_MIPS_26, R_MIPS_32, R_MIPS_GPREL16, R_MIPS_HI16, R_MIPS_LITERAL,
    R_MIPS_LO16, R_MIPS_NONE, R_MIPS_PC16,
};

/// One raw `Elf32_Rel` record decoded from a linked ELF32 (`--emit-relocs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawReloc {
    pub offset: u32,
    pub sym: u32,
    pub r_type: u8,
}

/// One final IRX `Elf32_Rel` record (`sym` is always `0` because addresses are image-relative).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IrxReloc {
    pub offset: u32,
    pub r_type: u8,
}

impl IrxReloc {
    #[inline]
    pub fn encode(self) -> [u8; 8] {
        let mut out = [0u8; 8];
        out[0..4].copy_from_slice(&self.offset.to_le_bytes());
        out[4..8].copy_from_slice(&(self.r_type as u32).to_le_bytes());
        out
    }
}

/// Parses an `SHT_REL` byte slice into [`RawReloc`] entries.
pub fn parse_raw_relocs(bytes: &[u8]) -> Result<Vec<RawReloc>, IrxError> {
    if !bytes.len().is_multiple_of(8) {
        return Err(IrxError::TruncatedFile);
    }
    let mut out = Vec::with_capacity(bytes.len() / 8);
    let mut pos = 0usize;
    while pos < bytes.len() {
        let offset = read_u32_le(bytes, pos)?;
        let info = read_u32_le(bytes, pos + 4)?;
        out.push(RawReloc {
            offset,
            sym: info >> 8,
            r_type: (info & 0xFF) as u8,
        });
        pos += 8;
    }
    Ok(out)
}

/// Filters and reorders MIPS relocations so every `R_MIPS_HI16` is immediately paired with its
/// matching `R_MIPS_LO16` as required by the PlayStation 2 IOP loader.
///
/// `section_vaddr` and `section_bytes` are used to verify offsets and detect unsafe shared-`lui`
/// sequences where multiple `LO16` instructions point to distinct addresses.
pub fn normalize_irx_relocs(
    raw: &[RawReloc],
    section_vaddr: u32,
    section_bytes: &[u8],
) -> Result<Vec<IrxReloc>, IrxError> {
    let sec_len = section_bytes.len() as u32;
    let sec_end = section_vaddr.saturating_add(sec_len);
    // Sort by instruction offset so merged input sections (`.text.startup`, `.text.*`)
    // appear in strict address order before HI16/LO16 pairing.
    let mut sorted = raw.to_vec();
    sorted.sort_by_key(|r| r.offset);

    let mut paired_lo: Vec<Option<usize>> = vec![None; sorted.len()];
    let mut lo_claimed = vec![false; sorted.len()];

    // Pass 1: exact register-matched HI16 -> LO16 pairs (cannot steal across a HI16 that
    // overwrites `hi_reg` or steal another HI16's exact LO16).
    for i in 0..sorted.len() {
        if sorted[i].r_type != R_MIPS_HI16 {
            continue;
        }
        validate_offset(sorted[i].offset, section_vaddr, sec_end, sec_len)?;
        let hi_word = read_sec_word(section_bytes, section_vaddr, sorted[i].offset)?;
        let hi_reg = (hi_word >> 16) & 0x1F;
        for j in (i + 1)..sorted.len() {
            if lo_claimed[j] {
                continue;
            }
            if sorted[j].r_type == R_MIPS_HI16 {
                let later_hi = read_sec_word(section_bytes, section_vaddr, sorted[j].offset)?;
                if ((later_hi >> 16) & 0x1F) == hi_reg {
                    break;
                }
                continue;
            }
            if sorted[j].r_type != R_MIPS_LO16 || sorted[j].sym != sorted[i].sym {
                continue;
            }
            let lo_word = read_sec_word(section_bytes, section_vaddr, sorted[j].offset)?;
            let lo_base_reg = (lo_word >> 21) & 0x1F;
            if lo_base_reg == hi_reg {
                paired_lo[i] = Some(j);
                lo_claimed[j] = true;
                break;
            }
        }
    }

    // Pass 2: fallback for indexed sequences (`lui $at, hi; addu $r, $at, $idx; lbu $v0, lo($r)`).
    // Because Pass 1 already claimed all exact-register LO16s, this never steals another HI16's LO16.
    // Stop scanning if a later HI16 overwrites `hi_reg`, preventing cross-function mis-pairing.
    for i in 0..sorted.len() {
        if sorted[i].r_type != R_MIPS_HI16 || paired_lo[i].is_some() {
            continue;
        }
        let hi_word = read_sec_word(section_bytes, section_vaddr, sorted[i].offset)?;
        let hi_reg = (hi_word >> 16) & 0x1F;
        for j in (i + 1)..sorted.len() {
            if sorted[j].r_type == R_MIPS_HI16 {
                let later_hi = read_sec_word(section_bytes, section_vaddr, sorted[j].offset)?;
                if ((later_hi >> 16) & 0x1F) == hi_reg {
                    break;
                }
                continue;
            }
            if !lo_claimed[j] && sorted[j].r_type == R_MIPS_LO16 && sorted[j].sym == sorted[i].sym
            {
                paired_lo[i] = Some(j);
                lo_claimed[j] = true;
                break;
            }
        }
    }

    // Pass 3: detect SplitHi16Hazard — one HI16 (`lui $r, hi`) shared by two LO16 uses on `$r`
    // for the same symbol with *distinct* low-16 immediates before `$r` is reloaded.
    // On a non-64KB-aligned IOP load base, one LO16 can cross 0x8000 (sign carry) while the
    // other does not, producing a silent 64 KB address corruption on PS2 hardware.
    for i in 0..sorted.len() {
        if sorted[i].r_type != R_MIPS_HI16 {
            continue;
        }
        let Some(lo_a_idx) = paired_lo[i] else {
            continue;
        };
        let hi_word = read_sec_word(section_bytes, section_vaddr, sorted[i].offset)?;
        let hi_reg = (hi_word >> 16) & 0x1F;
        let lo_a_word = read_sec_word(section_bytes, section_vaddr, sorted[lo_a_idx].offset)?;
        let lo_a_base = (lo_a_word >> 21) & 0x1F;
        if lo_a_base != hi_reg {
            continue;
        }
        let lo_a_imm = (lo_a_word & 0xFFFF) as u16;
        for k in (lo_a_idx + 1)..sorted.len() {
            if sorted[k].r_type == R_MIPS_HI16 {
                let later_hi = read_sec_word(section_bytes, section_vaddr, sorted[k].offset)?;
                if ((later_hi >> 16) & 0x1F) == hi_reg {
                    break;
                }
                continue;
            }
            if lo_claimed[k] || sorted[k].r_type != R_MIPS_LO16 || sorted[k].sym != sorted[i].sym {
                continue;
            }
            let lo_b_word = read_sec_word(section_bytes, section_vaddr, sorted[k].offset)?;
            let lo_b_base = (lo_b_word >> 21) & 0x1F;
            if lo_b_base == hi_reg {
                let lo_b_imm = (lo_b_word & 0xFFFF) as u16;
                if lo_b_imm != lo_a_imm {
                    return Err(IrxError::SplitHi16Hazard {
                        hi_offset: sorted[i].offset,
                        lo_a: sorted[lo_a_idx].offset,
                        lo_b: sorted[k].offset,
                    });
                }
            }
        }
    }

    let mut emitted = vec![false; sorted.len()];
    let mut out = Vec::with_capacity(sorted.len());

    for i in 0..sorted.len() {
        if emitted[i] {
            continue;
        }
        let r = sorted[i];
        match r.r_type {
            R_MIPS_NONE | R_MIPS_GPREL16 | R_MIPS_LITERAL | R_MIPS_PC16 => {
                emitted[i] = true;
            }
            R_MIPS_32 | R_MIPS_26 => {
                validate_offset(r.offset, section_vaddr, sec_end, sec_len)?;
                emitted[i] = true;
                out.push(IrxReloc {
                    offset: r.offset,
                    r_type: r.r_type,
                });
            }
            R_MIPS_HI16 => {
                let lo_idx = paired_lo[i].ok_or(IrxError::UnpairedHi16 { offset: r.offset })?;
                let lo = sorted[lo_idx];
                validate_offset(lo.offset, section_vaddr, sec_end, sec_len)?;
                emitted[i] = true;
                emitted[lo_idx] = true;
                out.push(IrxReloc {
                    offset: r.offset,
                    r_type: R_MIPS_HI16,
                });
                out.push(IrxReloc {
                    offset: lo.offset,
                    r_type: R_MIPS_LO16,
                });
            }
            R_MIPS_LO16 => {
                // Standalone LO16 (e.g., second use of an already-paired HI16 register).
                validate_offset(r.offset, section_vaddr, sec_end, sec_len)?;
                emitted[i] = true;
                out.push(IrxReloc {
                    offset: r.offset,
                    r_type: R_MIPS_LO16,
                });
            }
            other => {
                return Err(IrxError::UnsupportedRelocation {
                    offset: r.offset,
                    r_type: other,
                });
            }
        }
    }

    Ok(out)
}

#[inline]
fn validate_offset(offset: u32, sec_vaddr: u32, sec_end: u32, sec_len: u32) -> Result<(), IrxError> {
    if offset < sec_vaddr || offset.checked_add(4).is_none_or(|e| e > sec_end) {
        return Err(IrxError::RelocOutOfBounds {
            offset,
            section_size: sec_len,
        });
    }
    Ok(())
}

#[inline]
fn read_sec_word(section_bytes: &[u8], sec_vaddr: u32, offset: u32) -> Result<u32, IrxError> {
    let rel = (offset - sec_vaddr) as usize;
    read_u32_le(section_bytes, rel)
}

/// Simulates the PlayStation 2 IOP loader's base-address relocation algorithm on a scratch copy
/// of `load_image` at an arbitrary non-64KB-aligned `base_addr` (e.g. `0x0008_7300`).
pub fn simulate_relocation_dry_run(
    load_image: &[u8],
    relocs: &[IrxReloc],
    base_addr: u32,
) -> Result<(), IrxError> {
    let mut mem = load_image.to_vec();
    let mut i = 0usize;
    while i < relocs.len() {
        let r = relocs[i];
        let off = r.offset as usize;
        if off + 4 > mem.len() {
            return Err(IrxError::RelocOutOfBounds {
                offset: r.offset,
                section_size: mem.len() as u32,
            });
        }
        let word = u32::from_le_bytes([mem[off], mem[off + 1], mem[off + 2], mem[off + 3]]);
        match r.r_type {
            R_MIPS_32 => {
                let patched = word.wrapping_add(base_addr);
                mem[off..off + 4].copy_from_slice(&patched.to_le_bytes());
                i += 1;
            }
            R_MIPS_26 => {
                let target26 = word & 0x03FF_FFFF;
                let relocated = target26.wrapping_add(base_addr >> 2);
                if (relocated & !0x03FF_FFFF) != 0 {
                    return Err(IrxError::RelocationDryRunOverflow {
                        offset: r.offset,
                        r_type: r.r_type,
                    });
                }
                let patched = (word & 0xFC00_0000) | (relocated & 0x03FF_FFFF);
                mem[off..off + 4].copy_from_slice(&patched.to_le_bytes());
                i += 1;
            }
            R_MIPS_HI16 => {
                let next = relocs.get(i + 1).ok_or(IrxError::UnpairedHi16 { offset: r.offset })?;
                if next.r_type != R_MIPS_LO16 {
                    return Err(IrxError::UnpairedHi16 { offset: r.offset });
                }
                let lo_off = next.offset as usize;
                if lo_off + 4 > mem.len() {
                    return Err(IrxError::RelocOutOfBounds {
                        offset: next.offset,
                        section_size: mem.len() as u32,
                    });
                }
                let lo_word = u32::from_le_bytes([
                    mem[lo_off],
                    mem[lo_off + 1],
                    mem[lo_off + 2],
                    mem[lo_off + 3],
                ]);
                let hi_imm = (word & 0xFFFF) << 16;
                let lo_imm = (lo_word & 0xFFFF) as i16 as i32;
                let full_addr = (hi_imm as i32).wrapping_add(lo_imm) as u32;
                let new_addr = full_addr.wrapping_add(base_addr);
                let new_lo = (new_addr & 0xFFFF) as u16;
                let carry = if (new_lo & 0x8000) != 0 { 1u32 } else { 0u32 };
                let new_hi = ((new_addr >> 16).wrapping_add(carry)) & 0xFFFF;
                let patched_hi = (word & 0xFFFF_0000) | new_hi;
                let patched_lo = (lo_word & 0xFFFF_0000) | u32::from(new_lo);
                mem[off..off + 4].copy_from_slice(&patched_hi.to_le_bytes());
                mem[lo_off..lo_off + 4].copy_from_slice(&patched_lo.to_le_bytes());
                i += 2;
            }
            R_MIPS_LO16 => {
                let lo_imm = (word & 0xFFFF) as i16 as i32;
                let new_lo = (lo_imm.wrapping_add(base_addr as i32) as u32) & 0xFFFF;
                let patched = (word & 0xFFFF_0000) | new_lo;
                mem[off..off + 4].copy_from_slice(&patched.to_le_bytes());
                i += 1;
            }
            other => {
                return Err(IrxError::UnsupportedRelocation {
                    offset: r.offset,
                    r_type: other,
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hi16_and_lo16_are_paired_even_when_interleaved_by_r_mips_26() {
        // lui $v0, 0x0000 (0x3C020000) | jal 0x100 (0x0C000040) | addiu $v0, $v0, 0x0040 (0x24420040)
        let mut code = Vec::new();
        code.extend_from_slice(&0x3C02_0000_u32.to_le_bytes());
        code.extend_from_slice(&0x0C00_0040_u32.to_le_bytes());
        code.extend_from_slice(&0x2442_0040_u32.to_le_bytes());

        let raw = [
            RawReloc { offset: 0, sym: 5, r_type: R_MIPS_HI16 },
            RawReloc { offset: 4, sym: 9, r_type: R_MIPS_26 },
            RawReloc { offset: 8, sym: 5, r_type: R_MIPS_LO16 },
        ];
        let norm = normalize_irx_relocs(&raw, 0, &code).expect("should pair cleanly");
        assert_eq!(
            norm,
            vec![
                IrxReloc { offset: 0, r_type: R_MIPS_HI16 },
                IrxReloc { offset: 8, r_type: R_MIPS_LO16 },
                IrxReloc { offset: 4, r_type: R_MIPS_26 },
            ]
        );
        simulate_relocation_dry_run(&code, &norm, 0x0008_7FF0).expect("dry-run must pass");
    }

    #[test]
    fn indexed_lo16_does_not_steal_later_functions_lo16() {
        // Function A: lui $1, 0x0000 | addu $2, $1, $3 | lbu $4, 0x0100($2)
        // Function B: lui $1, 0x0000 | addiu $5, $1, 0x0200
        let mut code = Vec::new();
        code.extend_from_slice(&0x3C01_0000_u32.to_le_bytes()); // 0x00: lui $1, 0
        code.extend_from_slice(&0x0023_1021_u32.to_le_bytes()); // 0x04: addu $2, $1, $3
        code.extend_from_slice(&0x9044_0100_u32.to_le_bytes()); // 0x08: lbu $4, 0x100($2)
        code.extend_from_slice(&0x3C01_0000_u32.to_le_bytes()); // 0x0C: lui $1, 0
        code.extend_from_slice(&0x2425_0200_u32.to_le_bytes()); // 0x10: addiu $5, $1, 0x200

        let raw = [
            RawReloc { offset: 0x00, sym: 3, r_type: R_MIPS_HI16 },
            RawReloc { offset: 0x08, sym: 3, r_type: R_MIPS_LO16 },
            RawReloc { offset: 0x0C, sym: 3, r_type: R_MIPS_HI16 },
            RawReloc { offset: 0x10, sym: 3, r_type: R_MIPS_LO16 },
        ];
        let norm = normalize_irx_relocs(&raw, 0, &code).expect("must pair each HI16 locally");
        assert_eq!(
            norm,
            vec![
                IrxReloc { offset: 0x00, r_type: R_MIPS_HI16 },
                IrxReloc { offset: 0x08, r_type: R_MIPS_LO16 },
                IrxReloc { offset: 0x0C, r_type: R_MIPS_HI16 },
                IrxReloc { offset: 0x10, r_type: R_MIPS_LO16 },
            ]
        );
        simulate_relocation_dry_run(&code, &norm, 0x0008_7FF0).expect("dry-run must pass");
    }

    #[test]
    fn detects_split_hi16_hazard_with_distinct_lo16_offsets() {
        // lui $2, 0x0000 | lw $4, 0x0100($2) | lw $5, 0x0104($2)
        let mut code = Vec::new();
        code.extend_from_slice(&0x3C02_0000_u32.to_le_bytes()); // 0x00: lui $2, 0
        code.extend_from_slice(&0x8C44_0100_u32.to_le_bytes()); // 0x04: lw $4, 0x100($2)
        code.extend_from_slice(&0x8C45_0104_u32.to_le_bytes()); // 0x08: lw $5, 0x104($2)

        let raw = [
            RawReloc { offset: 0x00, sym: 7, r_type: R_MIPS_HI16 },
            RawReloc { offset: 0x04, sym: 7, r_type: R_MIPS_LO16 },
            RawReloc { offset: 0x08, sym: 7, r_type: R_MIPS_LO16 },
        ];
        assert_eq!(
            normalize_irx_relocs(&raw, 0, &code),
            Err(IrxError::SplitHi16Hazard {
                hi_offset: 0x00,
                lo_a: 0x04,
                lo_b: 0x08,
            })
        );
    }

    #[test]
    fn allows_shared_hi16_when_lo16_immediates_are_identical() {
        // lui $2, 0x0000 | lw $4, 0x0100($2) | sw $5, 0x0100($2)
        let mut code = Vec::new();
        code.extend_from_slice(&0x3C02_0000_u32.to_le_bytes()); // 0x00: lui $2, 0
        code.extend_from_slice(&0x8C44_0100_u32.to_le_bytes()); // 0x04: lw $4, 0x100($2)
        code.extend_from_slice(&0xAC45_0100_u32.to_le_bytes()); // 0x08: sw $5, 0x100($2)

        let raw = [
            RawReloc { offset: 0x00, sym: 7, r_type: R_MIPS_HI16 },
            RawReloc { offset: 0x04, sym: 7, r_type: R_MIPS_LO16 },
            RawReloc { offset: 0x08, sym: 7, r_type: R_MIPS_LO16 },
        ];
        assert!(normalize_irx_relocs(&raw, 0, &code).is_ok());
    }
}
