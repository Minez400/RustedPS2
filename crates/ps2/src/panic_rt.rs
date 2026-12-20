//! Safe PlayStation 2 crash handler glue delegating MIPS exception trampolines and stack
//! switching to `ps2_hal::panic_trampoline` while rendering with `ps2_engine::panic_screen`.

use core::panic::PanicInfo;

use ps2_engine::panic_screen::render_emergency_panic_screen;
use ps2_hal::panic_trampoline;

/// Installs PS2 EE CPU exception vectors (`SetVTLBRefillHandler` / `SetVCommonHandler`)
/// and the EE DMAC Bus Error (`DMAC(15)`) interrupt handler. Safe and idempotent.
#[inline]
pub fn install_crash_handlers() {
    panic_trampoline::install_crash_handlers(render_emergency_panic_screen);
}

/// Global PS2 Rust `#[panic_handler]` target invoked automatically by `#[ps2::main]`.
#[inline(never)]
pub fn panic_handler(info: &PanicInfo<'_>) -> ! {
    panic_trampoline::enter_rust_panic(info, render_emergency_panic_screen)
}

/// Immediately displays the RustedPS2 Panic Screen for an unrecoverable application error.
#[inline(never)]
pub fn trigger_panic(origin: &str, detail: &str) -> ! {
    panic_trampoline::enter_fatal_error(origin, detail, render_emergency_panic_screen)
}
