//! `#![no_std]` PlayStation 2 crash/panic snapshot ABI shared between MIPS exception trampolines,
//! DMAC Bus Error handlers, Rust `#[panic_handler]`, and the emergency GS Panic Screen renderer.

use core::fmt::{Arguments, Write};

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanicKind {
    RustPanic = 0,
    CpuException = 1,
    DmacBusError = 2,
    FatalError = 3,
}

impl PanicKind {
    #[inline]
    pub const fn title(self) -> &'static str {
        match self {
            Self::RustPanic => "RUST PANIC",
            Self::CpuException => "EE CPU EXCEPTION",
            Self::DmacBusError => "DMAC BUS ERROR",
            Self::FatalError => "FATAL ERROR",
        }
    }
}

/// Fixed-layout crash snapshot with ASM-written CPU register block at offsets `0..144`.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct PanicSnapshot {
    /// MIPS R5900 general-purpose registers `$0..=$31` (offset `0..128`).
    pub gprs: [u32; 32],
    /// COP0 `Cause` (`$13`, offset `128`).
    pub cause: u32,
    /// COP0 `Status` (`$12`, offset `132`).
    pub status: u32,
    /// COP0 `EPC` (`$14`, offset `136`).
    pub epc: u32,
    /// COP0 `BadVAddr` (`$8`, offset `140`).
    pub badvaddr: u32,
    /// EE DMAC `D_STAT` (`0x1000_E010`) snapshot.
    pub d_stat: u32,
    /// EE DMAC `D_CTRL` (`0x1000_E000`) snapshot.
    pub d_ctrl: u32,
    /// Faulting DMAC channel `CHCR`.
    pub fault_ch_chcr: u32,
    /// Faulting DMAC channel `MADR`.
    pub fault_ch_madr: u32,
    /// Faulting DMAC channel `TADR`.
    pub fault_ch_tadr: u32,
    /// Faulting DMAC channel `QWC`.
    pub fault_ch_qwc: u32,
    pub line: u32,
    pub col: u32,
    pub kind: PanicKind,
    pub exc_code: u8,
    pub fault_ch_idx: u8,
    pub file_len: u8,
    pub msg_len: u16,
    pub file: [u8; 96],
    pub msg: [u8; 256],
}

// Compile-time ABI pins for the MIPS Stage-1 exception trampoline (`crates/ps2/src/panic_rt.rs`).
pub const SNAP_OFF_GPRS: usize = 0;
pub const SNAP_OFF_CAUSE: usize = 128;
pub const SNAP_OFF_STATUS: usize = 132;
pub const SNAP_OFF_EPC: usize = 136;
pub const SNAP_OFF_BADVADDR: usize = 140;

const _: () = {
    assert!(core::mem::offset_of!(PanicSnapshot, gprs) == SNAP_OFF_GPRS);
    assert!(core::mem::offset_of!(PanicSnapshot, cause) == SNAP_OFF_CAUSE);
    assert!(core::mem::offset_of!(PanicSnapshot, status) == SNAP_OFF_STATUS);
    assert!(core::mem::offset_of!(PanicSnapshot, epc) == SNAP_OFF_EPC);
    assert!(core::mem::offset_of!(PanicSnapshot, badvaddr) == SNAP_OFF_BADVADDR);
};

impl PanicSnapshot {
    pub const fn empty() -> Self {
        Self {
            gprs: [0; 32],
            cause: 0,
            status: 0,
            epc: 0,
            badvaddr: 0,
            d_stat: 0,
            d_ctrl: 0,
            fault_ch_chcr: 0,
            fault_ch_madr: 0,
            fault_ch_tadr: 0,
            fault_ch_qwc: 0,
            line: 0,
            col: 0,
            kind: PanicKind::RustPanic,
            exc_code: 0,
            fault_ch_idx: 0xFF,
            file_len: 0,
            msg_len: 0,
            file: [0; 96],
            msg: [0; 256],
        }
    }

    /// Zeroes `self` in place without staging a 496-byte temporary on the stack.
    pub fn clear_in_place(&mut self) {
        self.gprs.fill(0);
        self.cause = 0;
        self.status = 0;
        self.epc = 0;
        self.badvaddr = 0;
        self.d_stat = 0;
        self.d_ctrl = 0;
        self.fault_ch_chcr = 0;
        self.fault_ch_madr = 0;
        self.fault_ch_tadr = 0;
        self.fault_ch_qwc = 0;
        self.line = 0;
        self.col = 0;
        self.kind = PanicKind::RustPanic;
        self.exc_code = 0;
        self.fault_ch_idx = 0xFF;
        self.file_len = 0;
        self.msg_len = 0;
        self.file.fill(0);
        self.msg.fill(0);
    }

    pub fn set_file(&mut self, s: &str) {
        self.file_len = copy_utf8_prefix(s, &mut self.file) as u8;
    }

    pub fn set_msg(&mut self, s: &str) {
        self.msg_len = copy_utf8_prefix(s, &mut self.msg) as u16;
    }

    pub fn write_msg_fmt(&mut self, args: Arguments<'_>) {
        let mut len = 0usize;
        let _ = Write::write_fmt(&mut FixedUtf8Writer(&mut self.msg, &mut len), args);
        self.msg_len = len as u16;
    }

    #[inline]
    pub fn file_str(&self) -> &str {
        let n = usize::from(self.file_len).min(self.file.len());
        core::str::from_utf8(&self.file[..n]).unwrap_or("")
    }

    #[inline]
    pub fn msg_str(&self) -> &str {
        let n = usize::from(self.msg_len).min(self.msg.len());
        core::str::from_utf8(&self.msg[..n]).unwrap_or("")
    }
}

fn copy_utf8_prefix(src: &str, dst: &mut [u8]) -> usize {
    let bytes = src.as_bytes();
    if bytes.len() <= dst.len() {
        dst[..bytes.len()].copy_from_slice(bytes);
        return bytes.len();
    }
    let mut end = dst.len();
    while end > 0 && !src.is_char_boundary(end) {
        end -= 1;
    }
    dst[..end].copy_from_slice(&bytes[..end]);
    end
}

struct FixedUtf8Writer<'a>(&'a mut [u8], &'a mut usize);

impl Write for FixedUtf8Writer<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let avail = self.0.len().saturating_sub(*self.1);
        if avail == 0 {
            return Ok(());
        }
        let n = copy_utf8_prefix(s, &mut self.0[*self.1..*self.1 + avail]);
        *self.1 += n;
        Ok(())
    }
}

/// Human-readable name for MIPS R5900 COP0 `Cause.ExcCode` (`(cause >> 2) & 0x1F`).
#[inline]
pub const fn exc_code_name(code: u8) -> &'static str {
    match code & 0x1F {
        0 => "INTERRUPT",
        1 => "TLB MODIFIED",
        2 => "TLB LOAD / IFETCH",
        3 => "TLB STORE",
        4 => "ADDRESS ERROR (LOAD)",
        5 => "ADDRESS ERROR (STORE)",
        6 => "BUS ERROR (IFETCH)",
        7 => "BUS ERROR (DATA)",
        8 => "SYSCALL",
        9 => "BREAKPOINT / TRAP",
        10 => "RESERVED INSTRUCTION",
        11 => "COPROCESSOR UNUSABLE",
        12 => "ARITHMETIC OVERFLOW",
        13 => "TRAP",
        15 => "FLOATING-POINT",
        _ => "UNKNOWN EXCEPTION",
    }
}

/// Human-readable name for EE DMAC channel / cause numbers (`0..=9`, `15`).
#[inline]
pub const fn dmac_channel_name(ch: u8) -> &'static str {
    match ch {
        0 => "VIF0",
        1 => "VIF1",
        2 => "GIF",
        3 => "FROM_IPU",
        4 => "TO_IPU",
        5 => "SIF0 (IOP->EE)",
        6 => "SIF1 (EE->IOP)",
        7 => "SIF2",
        8 => "FROM_SPR",
        9 => "TO_SPR",
        15 => "DMAC BUSERR",
        _ => "UNKNOWN CH",
    }
}

static PANIC_IN_PROGRESS: crate::critical::CriticalCell<bool> =
    crate::critical::CriticalCell::new(false);

/// Disables EE interrupts permanently (on MIPS) and claims the single-entry panic gate.
/// Returns `false` if a panic/exception is already active (preventing recursive double-faults).
pub fn try_enter_panic() -> bool {
    #[cfg(target_arch = "mips")]
    let _ = crate::syscall::disable_interrupts();
    PANIC_IN_PROGRESS.with(|active| {
        if *active {
            false
        } else {
            *active = true;
            true
        }
    })
}

#[cfg(not(target_arch = "mips"))]
pub fn reset_panic_guard_for_test() {
    PANIC_IN_PROGRESS.set(false);
}
