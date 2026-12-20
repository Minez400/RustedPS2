#![no_std]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

pub mod arena;
pub mod critical;
pub mod dmac;
pub mod gif;
pub mod gs_priv;
pub mod gs_regs;
pub mod mem;
pub mod mmio;
pub mod panic_ctx;
pub mod panic_trampoline;
pub mod startup;
pub mod sync;
pub mod syscall;
mod syscall_asm;
pub mod syscall_intr;
pub mod syscall_thread;
pub mod system;
pub mod thread;
pub mod timer;
pub mod timer_ext;
pub mod video_mode;
