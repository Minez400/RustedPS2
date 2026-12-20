use ps2_elf_check::{legalize_r5900_elf_in_place, verify_elf_bytes, CheckError, Violation};

/// Builds a minimal valid ELF32 little-endian EM_MIPS binary with one executable PT_LOAD segment.
fn build_minimal_mips_elf(entry: u32, vaddr: u32, words: &[u32]) -> Vec<u8> {
    let ehdr_size: usize = 52;
    let phdr_size: usize = 32;
    let code_offset: u32 = (ehdr_size + phdr_size) as u32;
    let code_size: u32 = (words.len() * 4) as u32;

    let mut buf = Vec::with_capacity(code_offset as usize + code_size as usize);
    // e_ident: ELF magic, ELFCLASS32, ELFDATA2LSB, EV_CURRENT
    buf.extend_from_slice(&[0x7F, b'E', b'L', b'F', 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    buf.extend_from_slice(&2u16.to_le_bytes()); // e_type = ET_EXEC
    buf.extend_from_slice(&8u16.to_le_bytes()); // e_machine = EM_MIPS
    buf.extend_from_slice(&1u32.to_le_bytes()); // e_version
    buf.extend_from_slice(&entry.to_le_bytes()); // e_entry
    buf.extend_from_slice(&(ehdr_size as u32).to_le_bytes()); // e_phoff
    buf.extend_from_slice(&0u32.to_le_bytes()); // e_shoff
    buf.extend_from_slice(&0u32.to_le_bytes()); // e_flags
    buf.extend_from_slice(&(ehdr_size as u16).to_le_bytes()); // e_ehsize
    buf.extend_from_slice(&(phdr_size as u16).to_le_bytes()); // e_phentsize
    buf.extend_from_slice(&1u16.to_le_bytes()); // e_phnum
    buf.extend_from_slice(&0u16.to_le_bytes()); // e_shentsize
    buf.extend_from_slice(&0u16.to_le_bytes()); // e_shnum
    buf.extend_from_slice(&0u16.to_le_bytes()); // e_shstrndx

    // PT_LOAD executable segment
    buf.extend_from_slice(&1u32.to_le_bytes()); // p_type = PT_LOAD
    buf.extend_from_slice(&code_offset.to_le_bytes()); // p_offset
    buf.extend_from_slice(&vaddr.to_le_bytes()); // p_vaddr
    buf.extend_from_slice(&vaddr.to_le_bytes()); // p_paddr
    buf.extend_from_slice(&code_size.to_le_bytes()); // p_filesz
    buf.extend_from_slice(&code_size.to_le_bytes()); // p_memsz
    buf.extend_from_slice(&5u32.to_le_bytes()); // p_flags = PF_R | PF_X
    buf.extend_from_slice(&16u32.to_le_bytes()); // p_align

    for &w in words {
        buf.extend_from_slice(&w.to_le_bytes());
    }
    buf
}

#[test]
fn accepts_valid_r5900_single_float_program() {
    // add.s $f0, $f1, $f2  => COP1 (0x11), fmt=S(16), ft=2, fs=1, fd=0, funct=0
    let add_s = (0x11 << 26) | (16 << 21) | (2 << 16) | (1 << 11);
    let nop = 0x0000_0000;
    let jr_ra = 0x03E0_0008;
    let elf = build_minimal_mips_elf(0x0010_0000, 0x0010_0000, &[add_s, jr_ra, nop]);

    let report = verify_elf_bytes(&elf).expect("valid PS2 ELF");
    assert!(report.is_clean(), "expected zero violations, got {:?}", report.violations);
    assert_eq!(report.entry_point, 0x0010_0000);
    assert_eq!(report.instructions_scanned, 3);
    assert_eq!(report.single_float_insns, 1);
}

#[test]
fn rejects_ll_sc_atomics_and_cop1_double_float() {
    let ll = 0x30 << 26; // LL
    let sc = 0x38 << 26; // SC
    let ldc1 = 0x35 << 26; // LDC1
    let add_d = (0x11 << 26) | (17 << 21); // COP1 fmt=D(17) add.d
    let special2_mul = 0x1C << 26; // MIPS32 SPECIAL2 collides with R5900 MMI
    let elf = build_minimal_mips_elf(
        0x0010_0000,
        0x0010_0000,
        &[ll, sc, ldc1, add_d, special2_mul],
    );

    let report = verify_elf_bytes(&elf).expect("ELF parses");
    assert!(!report.is_clean());
    assert!(report
        .violations
        .iter()
        .any(|v| matches!(v, Violation::ForbiddenAtomic { addr: 0x0010_0000, .. })));
    assert!(report
        .violations
        .iter()
        .any(|v| matches!(v, Violation::ForbiddenAtomic { addr: 0x0010_0004, .. })));
    assert!(report
        .violations
        .iter()
        .any(|v| matches!(v, Violation::ForbiddenDoubleFloat { addr: 0x0010_0008, .. })));
    assert!(report
        .violations
        .iter()
        .any(|v| matches!(v, Violation::ForbiddenDoubleFloat { addr: 0x0010_000C, .. })));
    assert!(report
        .violations
        .iter()
        .any(|v| matches!(v, Violation::ForbiddenMips32Collision { addr: 0x0010_0010, .. })));
}

#[test]
fn detects_r5900_short_loop_bug_but_allows_long_or_nop_padded_loops() {
    // 3-instruction short loop: addiu, bne -2, addiu (non-nop delay slot!)
    let addiu = (0x09 << 26) | (4 << 21) | (4 << 16) | 1;
    let bne_back_2 = (0x05 << 26) | (4 << 21) | (5 << 16) | ((-2i16) as u16 as u32);
    let elf_bug = build_minimal_mips_elf(0x0010_0000, 0x0010_0000, &[addiu, bne_back_2, addiu]);

    let report = verify_elf_bytes(&elf_bug).expect("ELF parses");
    assert!(
        report.violations.iter().any(|v| matches!(
            v,
            Violation::R5900ShortLoopBug {
                loop_start: 0x0010_0000,
                branch_addr: 0x0010_0004,
                insn_count: 3,
            }
        )),
        "expected R5900ShortLoopBug, got {:?}",
        report.violations
    );

    // 7-instruction loop (> 6 insns) is safe on R5900
    let bne_back_6 = (0x05 << 26) | (4 << 21) | (5 << 16) | ((-6i16) as u16 as u32);
    let elf_safe = build_minimal_mips_elf(
        0x0010_0000,
        0x0010_0000,
        &[addiu, addiu, addiu, addiu, addiu, bne_back_6, addiu],
    );
    let report_safe = verify_elf_bytes(&elf_safe).expect("ELF parses");
    assert!(report_safe.is_clean(), "expected clean 7-insn loop, got {:?}", report_safe.violations);
}

#[test]
fn rejects_non_ee_entry_point_and_invalid_elf() {
    let bad_entry = build_minimal_mips_elf(0x0000_1000, 0x0010_0000, &[0]);
    let report = verify_elf_bytes(&bad_entry).expect("ELF parses");
    assert!(report
        .violations
        .iter()
        .any(|v| matches!(v, Violation::InvalidEntryPoint { entry: 0x0000_1000 })));

    assert_eq!(verify_elf_bytes(b"not an elf"), Err(CheckError::InvalidElfHeader));
}

#[test]
fn rejects_load_segments_outside_ee_user_ram() {
    // A PT_LOAD segment targeting Scratchpad RAM (0x7000_0000) must be rejected.
    let bad_seg = build_minimal_mips_elf(0x0010_0000, 0x7000_0000, &[0]);
    let report = verify_elf_bytes(&bad_seg).expect("ELF parses");
    assert!(
        report
            .violations
            .iter()
            .any(|v| matches!(v, Violation::SegmentOutsideEeRam { vaddr: 0x7000_0000, .. })),
        "expected SegmentOutsideEeRam, got {:?}",
        report.violations
    );
}

#[test]
fn detects_and_legalizes_non_r5900_cop1_opcodes_seen_in_pcsx2() {
    // Exact opcodes reported by PCSX2 on LLVM mips2 output:
    let trunc_w_s = 0x4600_10CDu32; // trunc.w.s $f3, $f2 -> cvt.w.s $f3, $f2 (0x4600_10E4)
    let c_un_s = 0x4600_0031u32; // c.un.s -> c.f.s (0x4600_0030)
    let c_ult_s = 0x461B_0035u32; // c.ult.s -> c.lt.s (0x461B_0034)
    let c_ule_s = 0x4603_A837u32; // c.ule.s -> c.le.s (0x4603_A836)
    let mut elf = build_minimal_mips_elf(
        0x0010_0000,
        0x0010_0000,
        &[trunc_w_s, c_un_s, c_ult_s, c_ule_s],
    );

    let before = verify_elf_bytes(&elf).expect("ELF parses");
    assert_eq!(before.violations.len(), 4);
    assert!(before
        .violations
        .iter()
        .all(|v| matches!(v, Violation::UnsupportedR5900Cop1 { .. })));

    let stats = legalize_r5900_elf_in_place(&mut elf).expect("legalize");
    assert_eq!(stats.trunc_rewritten, 1);
    assert_eq!(stats.compares_rewritten, 3);

    let after = verify_elf_bytes(&elf).expect("ELF parses after legalize");
    assert!(after.is_clean(), "expected clean ELF after legalize, got {:?}", after.violations);

    // Confirm exact rewritten words at code offset 84 (52 + 32)
    let rd = |idx: usize| {
        let o = 84 + idx * 4;
        u32::from_le_bytes([elf[o], elf[o + 1], elf[o + 2], elf[o + 3]])
    };
    assert_eq!(rd(0), 0x4600_10E4);
    assert_eq!(rd(1), 0x4600_0030);
    assert_eq!(rd(2), 0x461B_0034);
    assert_eq!(rd(3), 0x4603_A836);
}

#[test]
fn rejects_bc1_with_nonzero_fcc_register() {
    // `bc1t $fcc1, +4`: op=0x11, rs=8 (BC1), rt=(1<<2)|1 = 5 -> (5 << 16)
    let bc1_fcc1 = (0x11u32 << 26) | (8u32 << 21) | (5u32 << 16) | 1;
    let elf = build_minimal_mips_elf(0x0010_0000, 0x0010_0000, &[bc1_fcc1, 0x0000_0000]);
    let report = verify_elf_bytes(&elf).expect("parse");
    assert!(
        report
            .violations
            .iter()
            .any(|v| matches!(v, Violation::UnsupportedR5900Cop1 { .. })),
        "BC1 with non-zero FCC must be flagged on R5900"
    );
}

#[test]
fn section_headers_prevent_scanning_or_patching_rodata_in_nmagic_pfx_segment() {
    // Build an ELF with ONE PF_X PT_LOAD containing both `.text` (clean NOPs) and `.rodata`
    // (containing an illegal TRUNC.W.S word 0x4600_10CD), separated by ELF32 Section Headers.
    let text_words: [u32; 2] = [0x0000_0000, 0x03E0_0008];
    let rodata_words: [u32; 2] = [0x4600_10CD, 0xC000_0000]; // TRUNC.W.S + LL inside data!
    let text_off = 52 + 32;
    let rodata_off = text_off + 8;
    let shoff = rodata_off + 8;

    let mut elf = vec![0u8; shoff + 3 * 40];
    elf[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
    elf[4] = 1;
    elf[5] = 1;
    elf[6] = 1;
    elf[16..18].copy_from_slice(&2u16.to_le_bytes());
    elf[18..20].copy_from_slice(&8u16.to_le_bytes());
    elf[24..28].copy_from_slice(&0x0010_0000u32.to_le_bytes());
    elf[28..32].copy_from_slice(&52u32.to_le_bytes());
    elf[32..36].copy_from_slice(&(shoff as u32).to_le_bytes());
    elf[40..42].copy_from_slice(&52u16.to_le_bytes());
    elf[42..44].copy_from_slice(&32u16.to_le_bytes());
    elf[44..46].copy_from_slice(&1u16.to_le_bytes());
    elf[46..48].copy_from_slice(&40u16.to_le_bytes());
    elf[48..50].copy_from_slice(&3u16.to_le_bytes());

    // PT_LOAD covering both .text and .rodata with PF_X
    elf[52..56].copy_from_slice(&1u32.to_le_bytes());
    elf[56..60].copy_from_slice(&(text_off as u32).to_le_bytes());
    elf[60..64].copy_from_slice(&0x0010_0000u32.to_le_bytes());
    elf[64..68].copy_from_slice(&0x0010_0000u32.to_le_bytes());
    elf[68..72].copy_from_slice(&16u32.to_le_bytes());
    elf[72..76].copy_from_slice(&16u32.to_le_bytes());
    elf[76..80].copy_from_slice(&5u32.to_le_bytes());

    for (i, w) in text_words.iter().enumerate() {
        elf[text_off + i * 4..text_off + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }
    for (i, w) in rodata_words.iter().enumerate() {
        elf[rodata_off + i * 4..rodata_off + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }

    // Section 1: .text (SHT_PROGBITS=1, SHF_ALLOC|SHF_EXECINSTR=6)
    let s1 = shoff + 40;
    elf[s1 + 4..s1 + 8].copy_from_slice(&1u32.to_le_bytes());
    elf[s1 + 8..s1 + 12].copy_from_slice(&6u32.to_le_bytes());
    elf[s1 + 12..s1 + 16].copy_from_slice(&0x0010_0000u32.to_le_bytes());
    elf[s1 + 16..s1 + 20].copy_from_slice(&(text_off as u32).to_le_bytes());
    elf[s1 + 20..s1 + 24].copy_from_slice(&8u32.to_le_bytes());

    // Section 2: .rodata (SHT_PROGBITS=1, SHF_ALLOC=2, NO EXECINSTR)
    let s2 = shoff + 80;
    elf[s2 + 4..s2 + 8].copy_from_slice(&1u32.to_le_bytes());
    elf[s2 + 8..s2 + 12].copy_from_slice(&2u32.to_le_bytes());
    elf[s2 + 12..s2 + 16].copy_from_slice(&0x0010_0008u32.to_le_bytes());
    elf[s2 + 16..s2 + 20].copy_from_slice(&(rodata_off as u32).to_le_bytes());
    elf[s2 + 20..s2 + 24].copy_from_slice(&8u32.to_le_bytes());

    let stats = legalize_r5900_elf_in_place(&mut elf).expect("legalize");
    assert_eq!(
        stats.trunc_rewritten + stats.compares_rewritten,
        0,
        ".rodata must never be patched"
    );
    assert_eq!(
        u32::from_le_bytes([elf[rodata_off], elf[rodata_off + 1], elf[rodata_off + 2], elf[rodata_off + 3]]),
        0x4600_10CD,
        ".rodata word must remain bit-for-bit untouched"
    );
    let report = verify_elf_bytes(&elf).expect("verify");
    assert!(report.is_clean(), "rodata must not trigger violations: {:?}", report.violations);
}

#[test]
fn legalizes_mips2_sqrt_s_fs_operand_into_r5900_ft_operand() {
    // MIPS-II `sqrt.s $f4, $f12`: fmt=S(16), ft=0, fs=12, fd=4, funct=0x04 -> 0x4600_6104
    let mips2_sqrt = (0x11u32 << 26) | (16 << 21) | (12 << 11) | (4 << 6) | 0x04;
    // R5900 `SQRT.S $f4, $f12`: fmt=S(16), ft=12, fs=0, fd=4, funct=0x04 -> 0x460C_0104
    let r5900_sqrt = (0x11u32 << 26) | (16 << 21) | (12 << 16) | (4 << 6) | 0x04;

    let mut elf = build_minimal_mips_elf(
        0x0010_0000,
        0x0010_0000,
        &[mips2_sqrt, 0x03E0_0008, 0x0000_0000],
    );
    let before = verify_elf_bytes(&elf).expect("verify unpatched sqrt.s");
    assert!(
        before
            .violations
            .iter()
            .any(|v| matches!(v, Violation::UnsupportedR5900Cop1 { .. })),
        "unpatched MIPS-II SQRT.S (fs != 0) must be flagged by verify_elf_bytes"
    );

    let stats = legalize_r5900_elf_in_place(&mut elf).expect("legalize sqrt.s");
    assert_eq!(stats.sqrt_rewritten, 1);
    let patched = u32::from_le_bytes([elf[84], elf[85], elf[86], elf[87]]);
    assert_eq!(patched, r5900_sqrt);

    let after = verify_elf_bytes(&elf).expect("verify legalized sqrt.s");
    assert!(after.is_clean(), "legalized R5900 SQRT.S must pass cleanly: {:?}", after.violations);
}

#[test]
fn detects_dmult_ddiv_cop1x_non_exec_entry_non_et_exec_and_stripped_rwx() {
    // SPECIAL funct 0x1C..=0x1F (DMULT/DMULTU/DDIV/DDIVU) and COP1X (op=0x13) trap on R5900.
    let dmult = 0x1Cu32;
    let ddivu = 0x1Fu32;
    let cop1x = 0x13u32 << 26;
    let elf = build_minimal_mips_elf(0x0010_0000, 0x0010_0000, &[dmult, ddivu, cop1x]);
    let rep = verify_elf_bytes(&elf).expect("parse");
    assert_eq!(rep.violations.len(), 3);
    assert!(rep
        .violations
        .iter()
        .any(|v| matches!(v, Violation::ForbiddenR5900Insn { mnemonic: "DMULT", .. })));
    assert!(rep
        .violations
        .iter()
        .any(|v| matches!(v, Violation::ForbiddenR5900Insn { mnemonic: "DDIVU", .. })));
    assert!(rep
        .violations
        .iter()
        .any(|v| matches!(v, Violation::ForbiddenR5900Insn { mnemonic: "COP1X", .. })));

    // Entry point in EE RAM but outside any executable segment must be rejected.
    let bad_entry = build_minimal_mips_elf(0x0018_0000, 0x0010_0000, &[0x03E0_0008, 0]);
    let rep_entry = verify_elf_bytes(&bad_entry).expect("parse");
    assert!(rep_entry
        .violations
        .iter()
        .any(|v| matches!(v, Violation::InvalidEntryPoint { entry: 0x0018_0000 })));

    // Non-ET_EXEC ELF (e.g. ET_REL = 1) must be rejected.
    let mut rel_elf = build_minimal_mips_elf(0x0010_0000, 0x0010_0000, &[0]);
    rel_elf[16..18].copy_from_slice(&1u16.to_le_bytes());
    assert_eq!(verify_elf_bytes(&rel_elf), Err(CheckError::UnsupportedElfType(1)));

    // Stripped ELF with writable PF_X segment (e.g. --nmagic merged RWX) must NOT be patched in-place.
    let mut rwx_elf = build_minimal_mips_elf(0x0010_0000, 0x0010_0000, &[0x4600_10CD]);
    // p_flags is at offset 52 + 24 = 76; set PF_R | PF_W | PF_X = 7
    rwx_elf[76..80].copy_from_slice(&7u32.to_le_bytes());
    assert_eq!(
        legalize_r5900_elf_in_place(&mut rwx_elf),
        Err(CheckError::StrippedWritableExecSegment)
    );
}
