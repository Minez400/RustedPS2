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
