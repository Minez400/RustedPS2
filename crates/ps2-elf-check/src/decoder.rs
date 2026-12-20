//! Pure MIPS III / R5900 32-bit instruction decoder used to detect
//! hardware-incompatible instructions and silicon errata.

const OP_SPECIAL: u32 = 0x00;
const OP_REGIMM: u32 = 0x01;
const OP_J: u32 = 0x02;
const OP_JAL: u32 = 0x03;
const OP_BEQ: u32 = 0x04;
const OP_BNE: u32 = 0x05;
const OP_BLEZ: u32 = 0x06;
const OP_BGTZ: u32 = 0x07;
const OP_COP1: u32 = 0x11;
const OP_COP1X: u32 = 0x13;
const OP_BEQL: u32 = 0x14;
const OP_BNEL: u32 = 0x15;
const OP_BLEZL: u32 = 0x16;
const OP_BGTZL: u32 = 0x17;
const OP_SPECIAL2_MMI: u32 = 0x1C;
const OP_SPECIAL3: u32 = 0x1F;
const OP_LL: u32 = 0x30;
const OP_LLD: u32 = 0x34;
const OP_LDC1: u32 = 0x35;
const OP_SC: u32 = 0x38;
const OP_SCD: u32 = 0x3C;
const OP_SDC1: u32 = 0x3D;

const COP1_FMT_BC: u32 = 8;
const COP1_FMT_S: u32 = 16;
const COP1_FMT_D: u32 = 17;
const COP1_FMT_W: u32 = 20;
const COP1_FMT_L: u32 = 21;

#[inline]
pub fn opcode(word: u32) -> u32 {
    (word >> 26) & 0x3F
}

#[inline]
pub fn rs(word: u32) -> u32 {
    (word >> 21) & 0x1F
}

#[inline]
pub fn rt(word: u32) -> u32 {
    (word >> 16) & 0x1F
}

#[inline]
pub fn funct(word: u32) -> u32 {
    word & 0x3F
}

#[inline]
pub fn is_nop(word: u32) -> bool {
    word == 0
}

/// R5900 lacks MIPS LL/SC/LLD/SCD atomic instructions (single-core EE).
#[inline]
pub fn is_forbidden_atomic(word: u32) -> bool {
    matches!(opcode(word), OP_LL | OP_LLD | OP_SC | OP_SCD)
}

/// R5900 COP1 FPU only implements 32-bit single-precision (`*.s`); double-precision (`*.d`),
/// 64-bit fixed (`*.l`), and `LDC1`/`SDC1` trap on real hardware.
#[inline]
pub fn is_forbidden_double_float(word: u32) -> bool {
    match opcode(word) {
        OP_LDC1 | OP_SDC1 => true,
        OP_COP1 => matches!(rs(word), COP1_FMT_D | COP1_FMT_L),
        _ => false,
    }
}

/// Returns true for hardware single-precision COP1 arithmetic/conversion instructions.
#[inline]
pub fn is_single_float_op(word: u32) -> bool {
    opcode(word) == OP_COP1 && rs(word) == COP1_FMT_S
}

/// Returns true if `word` is a `COP1` instruction (other than double-precision already caught by
/// `is_forbidden_double_float`) that does NOT exist in the Sony R5900 COP1 opcode table
/// (e.g. `TRUNC.W.S = 0x0D`, `C.UN.S = 0x31`, `C.ULT.S = 0x35`, `C.ULE.S = 0x37`).
#[inline]
pub fn is_unsupported_r5900_cop1(word: u32) -> bool {
    if opcode(word) != OP_COP1 {
        return false;
    }
    let fmt = rs(word);
    let f = funct(word);
    match fmt {
        // MFC1 (0), CFC1 (2), MTC1 (4), CTC1 (6)
        0 | 2 | 4 | 6 => false,
        // BC1 (8): R5900 only implements FCC0 (cc bits 20..18 == 0) with rt in {0..=3}
        COP1_FMT_BC => ((word >> 16) & 0x1F) > 3,
        // Handled separately by is_forbidden_double_float
        COP1_FMT_D | COP1_FMT_L => false,
        // Single-precision R5900 COP1.S whitelist (verified against PCSX2 R5900OpcodeTables)
        // Note: R5900 `SQRT.S` (0x04) reads `ft` (bits 20..16) with `fs == 0`; MIPS-II `fs != 0` is invalid!
        COP1_FMT_S => match f {
            0x00..=0x03
            | 0x05..=0x07
            | 0x16
            | 0x18..=0x1A
            | 0x1C..=0x1F
            | 0x24
            | 0x28
            | 0x29 => false,
            0x04 => ((word >> 11) & 0x1F) != 0,
            0x30 | 0x32 | 0x34 | 0x36 => (word & 0x07C0) != 0, // R5900 only has FCC0
            _ => true,
        },
        // COP1.W: R5900 only implements CVT.S.W (0x20)
        COP1_FMT_W => f != 0x20,
        _ => true,
    }
}

/// Opcode `0x1C` is MIPS32 `SPECIAL2` (e.g. `MUL`/`CLZ`), which collides with R5900 MMI!
/// Opcode `0x1F` is MIPS32r2 `SPECIAL3` (`EXT`/`INS`/`SEB`/`SEH`), nonexistent on R5900.
#[inline]
pub fn is_forbidden_mips32_collision(word: u32) -> bool {
    matches!(opcode(word), OP_SPECIAL2_MMI | OP_SPECIAL3)
}

/// R5900 omits MIPS-III 64-bit multiply/divide (`DMULT`/`DMULTU`/`DDIV`/`DDIVU`) and
/// MIPS-IV `COP1X` (`0x13`) instructions — all trigger Reserved Instruction traps on EE hardware.
#[inline]
pub fn forbidden_r5900_extended_mnemonic(word: u32) -> Option<&'static str> {
    match opcode(word) {
        OP_SPECIAL => match funct(word) {
            0x1C => Some("DMULT"),
            0x1D => Some("DMULTU"),
            0x1E => Some("DDIV"),
            0x1F => Some("DDIVU"),
            _ => None,
        },
        OP_COP1X => Some("COP1X"),
        _ => None,
    }
}

/// Returns the signed branch displacement (in instructions from delay slot) if `word`
/// is a conditional branch instruction.
pub fn conditional_branch_offset_insns(word: u32) -> Option<i32> {
    let op = opcode(word);
    let is_cond = match op {
        OP_BEQ | OP_BNE | OP_BLEZ | OP_BGTZ | OP_BEQL | OP_BNEL | OP_BLEZL | OP_BGTZL => true,
        OP_REGIMM => matches!(
            rt(word),
            0x00 | 0x01 | 0x02 | 0x03 | 0x10 | 0x11 | 0x12 | 0x13
        ),
        OP_COP1 => rs(word) == COP1_FMT_BC,
        _ => false,
    };
    if is_cond {
        Some((word as i16) as i32)
    } else {
        None
    }
}

/// Returns true for any branch, jump, syscall, or trap that breaks a tight R5900 short loop.
pub fn is_any_branch_or_jump(word: u32) -> bool {
    if conditional_branch_offset_insns(word).is_some() {
        return true;
    }
    match opcode(word) {
        OP_J | OP_JAL => true,
        OP_SPECIAL => matches!(funct(word), 0x08 | 0x09 | 0x0C | 0x0D),
        _ => false,
    }
}
