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
pub mod startup;
pub mod syscall;
pub mod timer;
pub mod video_mode;
