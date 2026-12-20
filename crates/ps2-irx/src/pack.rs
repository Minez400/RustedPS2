//! Converts a base-0 linked MIPS I ELF32 (`--emit-relocs`) into a PlayStation 2 `.irx` binary.

use crate::format::{
    align_up, read_u16_le, read_u32_le, EF_IOP_MIPS1, ELFCLASS32, ELFDATA2LSB, ELF_MAGIC, EM_MIPS,
    ET_EXEC, ET_IOP_IRX, EV_CURRENT, IOP_NO_MOD_ID, IopModHeader, IrxError, PF_R, PF_W, PF_X,
    PT_IOPMOD, PT_LOAD, SHF_ALLOC, SHF_EXECINSTR, SHF_INFO_LINK, SHF_WRITE, SHT_IOPMOD,
    SHT_NOBITS, SHT_NULL, SHT_PROGBITS, SHT_REL, SHT_STRTAB, SHT_SYMTAB,
};
use crate::reloc::{normalize_irx_relocs, parse_raw_relocs, IrxReloc};

/// Optional metadata overrides when packaging an ELF32 into an `.irx`.
#[derive(Clone, Debug, Default)]
pub struct IrxPackConfig {
    /// Override module name inside `.iopmod` (auto-discovered from `_irx_id` when `None`).
    pub module_name: Option<String>,
    /// Override BCD version inside `.iopmod` (auto-discovered from `_irx_id` when `None`).
    pub version_bcd: Option<u16>,
}

/// Summary statistics produced by [`pack_elf_to_irx`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrxPackStats {
    pub module_name: String,
    pub version_bcd: u16,
    pub entry: u32,
    pub text_size: u32,
    pub data_size: u32,
    pub bss_size: u32,
    pub reloc_count: usize,
    pub irx_bytes: usize,
}

#[derive(Clone, Debug)]
struct InSection<'a> {
    name: String,
    sh_type: u32,
    sh_flags: u32,
    sh_addr: u32,
    sh_info: u32,
    bytes: &'a [u8],
    sh_size: u32,
}

fn read_cstr(buf: &[u8], off: usize) -> Option<String> {
    if off >= buf.len() {
        return None;
    }
    let end = buf[off..].iter().position(|&b| b == 0)?;
    Some(String::from_utf8_lossy(&buf[off..off + end]).into_owned())
}

fn find_symbol_addr(
    elf: &[u8],
    sections: &[InSection<'_>],
    target_name: &str,
) -> Option<u32> {
    let symtab = sections.iter().find(|s| s.sh_type == SHT_SYMTAB)?;
    let strtab = sections
        .iter()
        .find(|s| s.sh_type == SHT_STRTAB && s.name == ".strtab")?;
    let mut pos = 0usize;
    while pos + 16 <= symtab.bytes.len() {
        let st_name = read_u32_le(symtab.bytes, pos).ok()? as usize;
        let st_value = read_u32_le(symtab.bytes, pos + 4).ok()?;
        let _ = elf;
        if let Some(name) = read_cstr(strtab.bytes, st_name) {
            if name == target_name {
                return Some(st_value);
            }
        }
        pos += 16;
    }
    None
}

/// Packs a `rust-lld --emit-relocs` MIPS I ELF32 linked at `0x0000_0000` into a PlayStation 2 `.irx`.
pub fn pack_elf_to_irx(
    elf: &[u8],
    cfg: &IrxPackConfig,
) -> Result<(Vec<u8>, IrxPackStats), IrxError> {
    if elf.len() < 52 || elf[0..4] != ELF_MAGIC {
        return Err(IrxError::InvalidElfHeader);
    }
    if elf[4] != ELFCLASS32 || elf[5] != ELFDATA2LSB {
        return Err(IrxError::UnsupportedElf("expected ELF32 little-endian".into()));
    }
    let e_type = read_u16_le(elf, 16)?;
    let e_machine = read_u16_le(elf, 18)?;
    if e_machine != EM_MIPS {
        return Err(IrxError::UnsupportedElf(format!("expected EM_MIPS, got {e_machine}")));
    }
    if e_type != ET_EXEC {
        return Err(IrxError::UnsupportedElf(format!(
            "expected static ET_EXEC input linked with --emit-relocs, got 0x{e_type:04X}"
        )));
    }

    let entry = read_u32_le(elf, 24)?;
    let shoff = read_u32_le(elf, 32)? as usize;
    let shentsize = read_u16_le(elf, 46)? as usize;
    let shnum = read_u16_le(elf, 48)? as usize;
    let shstrndx = read_u16_le(elf, 50)? as usize;
    if shoff == 0 || shentsize < 40 || shnum == 0 || shstrndx >= shnum {
        return Err(IrxError::InvalidElfHeader);
    }

    let shstr_hdr = shstrndx
        .checked_mul(shentsize)
        .and_then(|off| shoff.checked_add(off))
        .ok_or(IrxError::InvalidElfHeader)?;
    let shstr_off = read_u32_le(elf, shstr_hdr.checked_add(16).ok_or(IrxError::TruncatedFile)?)? as usize;
    let shstr_sz = read_u32_le(elf, shstr_hdr.checked_add(20).ok_or(IrxError::TruncatedFile)?)? as usize;
    let shstr_end = shstr_off.checked_add(shstr_sz).ok_or(IrxError::TruncatedFile)?;
    let shstr_bytes = elf.get(shstr_off..shstr_end).ok_or(IrxError::TruncatedFile)?;

    let mut sections = Vec::with_capacity(shnum);
    for idx in 0..shnum {
        let base = idx
            .checked_mul(shentsize)
            .and_then(|off| shoff.checked_add(off))
            .ok_or(IrxError::TruncatedFile)?;
        let sh_name = read_u32_le(elf, base)? as usize;
        let sh_type = read_u32_le(elf, base + 4)?;
        let sh_flags = read_u32_le(elf, base + 8)?;
        let sh_addr = read_u32_le(elf, base + 12)?;
        let sh_offset = read_u32_le(elf, base + 16)? as usize;
        let sh_size = read_u32_le(elf, base + 20)?;
        let sh_info = read_u32_le(elf, base + 28)?;
        let name = read_cstr(shstr_bytes, sh_name).unwrap_or_default();
        let bytes = if sh_type == SHT_NOBITS || sh_size == 0 {
            &[]
        } else {
            let end = sh_offset
                .checked_add(sh_size as usize)
                .ok_or(IrxError::TruncatedFile)?;
            elf.get(sh_offset..end).ok_or(IrxError::TruncatedFile)?
        };
        sections.push(InSection {
            name,
            sh_type,
            sh_flags,
            sh_addr,
            sh_info,
            bytes,
            sh_size,
        });
    }

    let text_idx = sections
        .iter()
        .position(|s| s.name == ".text")
        .ok_or(IrxError::MissingSection(".text"))?;
    let rodata_idx = sections.iter().position(|s| s.name == ".rodata");
    let data_idx = sections.iter().position(|s| s.name == ".data");
    let bss_idx = sections.iter().position(|s| s.name == ".bss");

    if sections[text_idx].sh_addr != 0 {
        return Err(IrxError::NonZeroBaseAddress(sections[text_idx].sh_addr));
    }

    // Build contiguous base-0 load image spanning all ALLOC PROGBITS sections up to .bss start.
    let mut load_end = sections[text_idx].sh_size as usize;
    for s in &sections {
        if s.sh_type == SHT_PROGBITS && (s.sh_flags & SHF_ALLOC) != 0 && s.sh_size > 0 {
            let end = (s.sh_addr as usize)
                .checked_add(s.sh_size as usize)
                .ok_or(IrxError::InvalidElfHeader)?;
            if end > load_end {
                load_end = end;
            }
        }
    }
    if let Some(bi) = bss_idx {
        let bss_start = sections[bi].sh_addr as usize;
        if bss_start > load_end {
            load_end = bss_start;
        }
    }
    let filesz = align_up(load_end, 16);
    let mut load_image = vec![0u8; filesz];
    for s in &sections {
        if s.sh_type == SHT_PROGBITS && (s.sh_flags & SHF_ALLOC) != 0 && !s.bytes.is_empty() {
            let dst = s.sh_addr as usize;
            let dst_end = dst.checked_add(s.bytes.len()).ok_or(IrxError::InvalidElfHeader)?;
            load_image[dst..dst_end].copy_from_slice(s.bytes);
        }
    }

    let text_size = align_up(sections[text_idx].sh_size as usize, 16) as u32;
    let data_size = (filesz as u32).saturating_sub(text_size);
    let bss_size = match bss_idx {
        Some(i) if sections[i].sh_size > 0 => {
            let bss_raw_end = (sections[i].sh_addr as usize)
                .checked_add(sections[i].sh_size as usize)
                .ok_or(IrxError::InvalidElfHeader)?;
            let bss_end = align_up(bss_raw_end, 16);
            bss_end.saturating_sub(filesz) as u32
        }
        _ => 0,
    };
    let gp = find_symbol_addr(elf, &sections, "_gp").unwrap_or(0);

    // Resolve optional `_irx_id` (`{ name: u32, version: u16 }`) from `.iop.modid` in `.data`.
    let irx_id_addr = find_symbol_addr(elf, &sections, "_irx_id");
    let (auto_name, auto_ver) = if let Some(id_addr) = irx_id_addr {
        let off = id_addr as usize;
        if off + 8 <= load_image.len() {
            let name_ptr = read_u32_le(&load_image, off)? as usize;
            let ver = read_u16_le(&load_image, off + 4)?;
            let name = read_cstr(&load_image, name_ptr).unwrap_or_default();
            (Some(name), Some(ver))
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    let module_name = cfg
        .module_name
        .clone()
        .or(auto_name)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "rps2_module".to_string());
    let version_bcd = cfg.version_bcd.or(auto_ver).unwrap_or(0x0100);

    // Collect & normalize SHT_REL entries for ALL SHF_ALLOC PROGBITS sections (not only
    // `.text`/`.rodata`/`.data`, so `.iop.export.*`, `.data.rel.ro`, `.sdata`, etc. are never dropped).
    let collect_relocs = |target_idx: usize| -> Result<Vec<IrxReloc>, IrxError> {
        let mut raw_all = Vec::new();
        for s in &sections {
            if s.sh_type == SHT_REL && (s.sh_info as usize) == target_idx {
                raw_all.extend(parse_raw_relocs(s.bytes)?);
            }
        }
        if raw_all.is_empty() {
            return Ok(Vec::new());
        }
        let target = &sections[target_idx];
        normalize_irx_relocs(&raw_all, target.sh_addr, target.bytes)
    };

    let mut rel_text = collect_relocs(text_idx)?;
    let mut rel_rodata = match rodata_idx {
        Some(i) => collect_relocs(i)?,
        None => Vec::new(),
    };
    let mut rel_data = match data_idx {
        Some(i) => collect_relocs(i)?,
        None => Vec::new(),
    };

    let has_emitted_rodata = rodata_idx.is_some_and(|i| sections[i].sh_size > 0);
    let has_emitted_data = data_idx.is_some_and(|i| sections[i].sh_size > 0);
    for (idx, sec) in sections.iter().enumerate() {
        if idx == text_idx || Some(idx) == rodata_idx || Some(idx) == data_idx {
            continue;
        }
        if sec.sh_type != SHT_PROGBITS || (sec.sh_flags & SHF_ALLOC) == 0 || sec.sh_size == 0 {
            continue;
        }
        let extra = collect_relocs(idx)?;
        if extra.is_empty() {
            continue;
        }
        if (sec.sh_flags & SHF_EXECINSTR) != 0 {
            rel_text.extend(extra);
        } else if (sec.sh_flags & SHF_WRITE) != 0 && has_emitted_data {
            rel_data.extend(extra);
        } else if has_emitted_rodata {
            rel_rodata.extend(extra);
        } else {
            rel_text.extend(extra);
        }
    }
    let total_relocs = rel_text.len() + rel_rodata.len() + rel_data.len();

    let iopmod = IopModHeader {
        mod_id_ptr: irx_id_addr.unwrap_or(IOP_NO_MOD_ID),
        entry,
        gp,
        text_size,
        data_size,
        bss_size,
        version_bcd,
        name: module_name.clone(),
    };
    let iopmod_bytes = iopmod.to_bytes();

    let irx = assemble_irx_binary(
        &iopmod,
        &iopmod_bytes,
        &load_image,
        &sections,
        text_idx,
        rodata_idx,
        data_idx,
        bss_idx,
        &rel_text,
        &rel_rodata,
        &rel_data,
    );

    let stats = IrxPackStats {
        module_name,
        version_bcd,
        entry,
        text_size,
        data_size,
        bss_size,
        reloc_count: total_relocs,
        irx_bytes: irx.len(),
    };
    Ok((irx, stats))
}

struct OutShdr {
    name: &'static str,
    sh_type: u32,
    sh_flags: u32,
    sh_addr: u32,
    sh_offset: u32,
    sh_size: u32,
    sh_link: u32,
    sh_info: u32,
    sh_align: u32,
    sh_entsize: u32,
}

#[allow(clippy::too_many_arguments)]
fn assemble_irx_binary(
    iopmod: &IopModHeader,
    iopmod_bytes: &[u8],
    load_image: &[u8],
    in_secs: &[InSection<'_>],
    text_idx: usize,
    rodata_idx: Option<usize>,
    data_idx: Option<usize>,
    bss_idx: Option<usize>,
    rel_text: &[IrxReloc],
    rel_rodata: &[IrxReloc],
    rel_data: &[IrxReloc],
) -> Vec<u8> {
    // Layout: [ELF32 Header 52B] [2x PHDR 64B] [.iopmod] [pad16] [PT_LOAD image] [.rel.*] [.shstrtab] [.symtab 16B] [.strtab 1B] [SHDRs]
    let iopmod_off = 52 + 2 * 32; // 0x74
    let load_off = align_up(iopmod_off + iopmod_bytes.len(), 16);

    let mut out = vec![0u8; load_off + load_image.len()];
    out[iopmod_off..iopmod_off + iopmod_bytes.len()].copy_from_slice(iopmod_bytes);
    out[load_off..load_off + load_image.len()].copy_from_slice(load_image);

    let mut shdrs: Vec<OutShdr> = Vec::with_capacity(14);
    shdrs.push(OutShdr {
        name: "",
        sh_type: SHT_NULL,
        sh_flags: 0,
        sh_addr: 0,
        sh_offset: 0,
        sh_size: 0,
        sh_link: 0,
        sh_info: 0,
        sh_align: 0,
        sh_entsize: 0,
    });
    shdrs.push(OutShdr {
        name: ".iopmod",
        sh_type: SHT_IOPMOD,
        sh_flags: 0,
        sh_addr: 0,
        sh_offset: iopmod_off as u32,
        sh_size: iopmod_bytes.len() as u32,
        sh_link: 0,
        sh_info: 0,
        sh_align: 4,
        sh_entsize: 0,
    });

    let push_rel = |out_buf: &mut Vec<u8>, rels: &[IrxReloc]| -> (u32, u32) {
        let pad = align_up(out_buf.len(), 4);
        out_buf.resize(pad, 0);
        let off = out_buf.len() as u32;
        for r in rels {
            out_buf.extend_from_slice(&r.encode());
        }
        (off, (rels.len() * 8) as u32)
    };

    // Track indices where sh_link needs patching to `.symtab` once known.
    let mut rel_shdr_indices = Vec::new();

    // .text + .rel.text
    let text_out_idx = shdrs.len() as u32;
    shdrs.push(OutShdr {
        name: ".text",
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC | SHF_EXECINSTR,
        sh_addr: 0,
        sh_offset: load_off as u32,
        sh_size: in_secs[text_idx].sh_size,
        sh_link: 0,
        sh_info: 0,
        sh_align: 16,
        sh_entsize: 0,
    });
    if !rel_text.is_empty() {
        let (off, sz) = push_rel(&mut out, rel_text);
        rel_shdr_indices.push(shdrs.len());
        shdrs.push(OutShdr {
            name: ".rel.text",
            sh_type: SHT_REL,
            sh_flags: SHF_INFO_LINK,
            sh_addr: 0,
            sh_offset: off,
            sh_size: sz,
            sh_link: 0,
            sh_info: text_out_idx,
            sh_align: 4,
            sh_entsize: 8,
        });
    }

    // .rodata + .rel.rodata
    if let Some(ri) = rodata_idx {
        let s = &in_secs[ri];
        if s.sh_size > 0 {
            let ro_out_idx = shdrs.len() as u32;
            shdrs.push(OutShdr {
                name: ".rodata",
                sh_type: SHT_PROGBITS,
                sh_flags: SHF_ALLOC,
                sh_addr: s.sh_addr,
                sh_offset: (load_off as u32) + s.sh_addr,
                sh_size: s.sh_size,
                sh_link: 0,
                sh_info: 0,
                sh_align: 16,
                sh_entsize: 0,
            });
            if !rel_rodata.is_empty() {
                let (off, sz) = push_rel(&mut out, rel_rodata);
                rel_shdr_indices.push(shdrs.len());
                shdrs.push(OutShdr {
                    name: ".rel.rodata",
                    sh_type: SHT_REL,
                    sh_flags: SHF_INFO_LINK,
                    sh_addr: 0,
                    sh_offset: off,
                    sh_size: sz,
                    sh_link: 0,
                    sh_info: ro_out_idx,
                    sh_align: 4,
                    sh_entsize: 8,
                });
            }
        }
    }

    // .data + .rel.data
    if let Some(di) = data_idx {
        let s = &in_secs[di];
        if s.sh_size > 0 {
            let d_out_idx = shdrs.len() as u32;
            shdrs.push(OutShdr {
                name: ".data",
                sh_type: SHT_PROGBITS,
                sh_flags: SHF_ALLOC | SHF_WRITE,
                sh_addr: s.sh_addr,
                sh_offset: (load_off as u32) + s.sh_addr,
                sh_size: s.sh_size,
                sh_link: 0,
                sh_info: 0,
                sh_align: 16,
                sh_entsize: 0,
            });
            if !rel_data.is_empty() {
                let (off, sz) = push_rel(&mut out, rel_data);
                rel_shdr_indices.push(shdrs.len());
                shdrs.push(OutShdr {
                    name: ".rel.data",
                    sh_type: SHT_REL,
                    sh_flags: SHF_INFO_LINK,
                    sh_addr: 0,
                    sh_offset: off,
                    sh_size: sz,
                    sh_link: 0,
                    sh_info: d_out_idx,
                    sh_align: 4,
                    sh_entsize: 8,
                });
            }
        }
    }

    // .bss
    if let Some(bi) = bss_idx {
        let s = &in_secs[bi];
        if s.sh_size > 0 {
            shdrs.push(OutShdr {
                name: ".bss",
                sh_type: SHT_NOBITS,
                sh_flags: SHF_ALLOC | SHF_WRITE,
                sh_addr: s.sh_addr,
                sh_offset: (load_off + load_image.len()) as u32,
                sh_size: s.sh_size,
                sh_link: 0,
                sh_info: 0,
                sh_align: 16,
                sh_entsize: 0,
            });
        }
    }

    // .shstrtab, .symtab (1 null symbol), .strtab (1 null byte)
    let shstr_idx = shdrs.len() as u16;
    let symtab_idx = (shdrs.len() + 1) as u32;
    let strtab_idx = (shdrs.len() + 2) as u32;
    for idx in rel_shdr_indices {
        shdrs[idx].sh_link = symtab_idx;
    }

    let mut shstrtab = vec![0u8];
    let mut name_offsets = Vec::with_capacity(shdrs.len() + 3);
    for sh in &shdrs {
        if sh.name.is_empty() {
            name_offsets.push(0u32);
        } else {
            name_offsets.push(shstrtab.len() as u32);
            shstrtab.extend_from_slice(sh.name.as_bytes());
            shstrtab.push(0);
        }
    }
    for extra in [".shstrtab", ".symtab", ".strtab"] {
        name_offsets.push(shstrtab.len() as u32);
        shstrtab.extend_from_slice(extra.as_bytes());
        shstrtab.push(0);
    }

    let shstr_off = out.len() as u32;
    out.extend_from_slice(&shstrtab);
    let sym_off = align_up(out.len(), 4) as u32;
    out.resize(sym_off as usize + 16, 0);
    let str_off = out.len() as u32;
    out.push(0);

    shdrs.push(OutShdr {
        name: ".shstrtab",
        sh_type: SHT_STRTAB,
        sh_flags: 0,
        sh_addr: 0,
        sh_offset: shstr_off,
        sh_size: shstrtab.len() as u32,
        sh_link: 0,
        sh_info: 0,
        sh_align: 1,
        sh_entsize: 0,
    });
    shdrs.push(OutShdr {
        name: ".symtab",
        sh_type: SHT_SYMTAB,
        sh_flags: 0,
        sh_addr: 0,
        sh_offset: sym_off,
        sh_size: 16,
        sh_link: strtab_idx,
        sh_info: 1,
        sh_align: 4,
        sh_entsize: 16,
    });
    shdrs.push(OutShdr {
        name: ".strtab",
        sh_type: SHT_STRTAB,
        sh_flags: 0,
        sh_addr: 0,
        sh_offset: str_off,
        sh_size: 1,
        sh_link: 0,
        sh_info: 0,
        sh_align: 1,
        sh_entsize: 0,
    });

    let shoff = align_up(out.len(), 4) as u32;
    out.resize(shoff as usize, 0);
    for (idx, sh) in shdrs.iter().enumerate() {
        out.extend_from_slice(&name_offsets[idx].to_le_bytes());
        out.extend_from_slice(&sh.sh_type.to_le_bytes());
        out.extend_from_slice(&sh.sh_flags.to_le_bytes());
        out.extend_from_slice(&sh.sh_addr.to_le_bytes());
        out.extend_from_slice(&sh.sh_offset.to_le_bytes());
        out.extend_from_slice(&sh.sh_size.to_le_bytes());
        out.extend_from_slice(&sh.sh_link.to_le_bytes());
        out.extend_from_slice(&sh.sh_info.to_le_bytes());
        out.extend_from_slice(&sh.sh_align.to_le_bytes());
        out.extend_from_slice(&sh.sh_entsize.to_le_bytes());
    }

    // Write ELF32 header (52 bytes).
    out[0..4].copy_from_slice(&ELF_MAGIC);
    out[4] = ELFCLASS32;
    out[5] = ELFDATA2LSB;
    out[6] = EV_CURRENT;
    out[16..18].copy_from_slice(&ET_IOP_IRX.to_le_bytes());
    out[18..20].copy_from_slice(&EM_MIPS.to_le_bytes());
    out[20..24].copy_from_slice(&1u32.to_le_bytes());
    out[24..28].copy_from_slice(&iopmod.entry.to_le_bytes());
    out[28..32].copy_from_slice(&52u32.to_le_bytes()); // e_phoff
    out[32..36].copy_from_slice(&shoff.to_le_bytes());
    out[36..40].copy_from_slice(&EF_IOP_MIPS1.to_le_bytes());
    out[40..42].copy_from_slice(&52u16.to_le_bytes());
    out[42..44].copy_from_slice(&32u16.to_le_bytes());
    out[44..46].copy_from_slice(&2u16.to_le_bytes());
    out[46..48].copy_from_slice(&40u16.to_le_bytes());
    out[48..50].copy_from_slice(&(shdrs.len() as u16).to_le_bytes());
    out[50..52].copy_from_slice(&shstr_idx.to_le_bytes());

    // Write PH[0] (PT_IOPMOD) & PH[1] (PT_LOAD).
    let write_phdr = |buf: &mut [u8], pos: usize, fields: [u32; 8]| {
        for (k, val) in fields.iter().enumerate() {
            buf[pos + k * 4..pos + k * 4 + 4].copy_from_slice(&val.to_le_bytes());
        }
    };
    write_phdr(
        &mut out,
        52,
        [PT_IOPMOD, iopmod_off as u32, 0, 0, iopmod_bytes.len() as u32, 0, PF_R, 4],
    );
    let memsz = (load_image.len() as u32).saturating_add(iopmod.bss_size);
    write_phdr(
        &mut out,
        84,
        [PT_LOAD, load_off as u32, 0, 0, load_image.len() as u32, memsz, PF_R | PF_W | PF_X, 16],
    );

    out
}
