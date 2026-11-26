//! Single-core EE critical sections using R5900 `DI` (`0x42000039`), `EI` (`0x42000038`),
//! and `SYNC.P` (`0x0000040F`) — replaces MIPS `LL`/`SC` atomics absent on R5900.

/// Executes `f` with EE interrupts disabled (`DI; SYNC.P` ... `EI; SYNC.P`) on MIPS R5900.
/// On non-MIPS hosts (unit tests), executes `f` directly.
#[inline]
pub fn without_interrupts<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(target_arch = "mips")]
    unsafe {
        core::arch::asm!(
            ".word 0x42000039", // R5900 DI
            ".word 0x0000040F", // R5900 SYNC.P
            options(nomem, nostack)
        );
    }

    let result = f();

    #[cfg(target_arch = "mips")]
    unsafe {
        core::arch::asm!(
            ".word 0x42000038", // R5900 EI
            ".word 0x0000040F", // R5900 SYNC.P
            options(nomem, nostack)
        );
    }

    result
}

/// Halts the current thread safely forever (using R5900 `nop`-padded spin on MIPS).
#[inline(never)]
pub fn halt_forever() -> ! {
    loop {
        #[cfg(target_arch = "mips")]
        unsafe {
            core::arch::asm!(
                "nop", "nop", "nop", "nop", "nop", "nop",
                options(nomem, nostack)
            );
        }
        #[cfg(not(target_arch = "mips"))]
        core::hint::spin_loop();
    }
}
