//! Single-core EE critical sections preserving prior `COP0 Status.EIE` interrupt state.

/// Executes `f` with EE interrupts disabled (`DI; SYNC.P` ... restoring prior `EI` state) on MIPS R5900.
/// Nestable safely when already called with interrupts disabled.
#[inline]
pub fn without_interrupts<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(target_arch = "mips")]
    let was_enabled = crate::syscall::disable_interrupts();

    let result = f();

    #[cfg(target_arch = "mips")]
    if was_enabled {
        let _ = crate::syscall::enable_interrupts();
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
