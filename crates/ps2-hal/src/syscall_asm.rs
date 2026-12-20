//! Out-of-line MIPS R5900 `extern "C"` EE BIOS syscall trampolines (`ps2sdk/ee/kernel/src/syscalls.S`).
//!
//! Calling these via standard `extern "C"` guarantees LLVM respects the full MIPS `o32` caller-saved
//! clobber set (`$1..$15`, `$24`, `$25`, `$31`, `$f0..$f19`, `hi`/`lo`) across EE BIOS syscalls.

#[cfg(target_arch = "mips")]
use crate::syscall::EeSemaAttr;

#[cfg(target_arch = "mips")]
core::arch::global_asm!(
    r#"
    .section .text, "ax", @progbits
    .set noreorder
    .set noat

    .globl _ps2_sys_set_gs_crt
    .ent _ps2_sys_set_gs_crt
_ps2_sys_set_gs_crt:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x02
    .end _ps2_sys_set_gs_crt

    .globl _ps2_sys_flush_cache
    .ent _ps2_sys_flush_cache
_ps2_sys_flush_cache:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x64
    .end _ps2_sys_flush_cache

    .globl _ps2_sys_set_vtlb_refill_handler
    .ent _ps2_sys_set_vtlb_refill_handler
_ps2_sys_set_vtlb_refill_handler:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x0D
    .end _ps2_sys_set_vtlb_refill_handler

    .globl _ps2_sys_set_vcommon_handler
    .ent _ps2_sys_set_vcommon_handler
_ps2_sys_set_vcommon_handler:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x0E
    .end _ps2_sys_set_vcommon_handler

    .globl _ps2_sys_exit
    .ent _ps2_sys_exit
_ps2_sys_exit:
    addiu   $3, $0, 0x04
    jal     _ps2_raw_syscall
    nop
1:
    nop
    nop
    nop
    nop
    nop
    nop
    j       1b
    nop
    .end _ps2_sys_exit

    .globl _ps2_sys_load_exec_ps2
    .ent _ps2_sys_load_exec_ps2
_ps2_sys_load_exec_ps2:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x06
    .end _ps2_sys_load_exec_ps2

    .globl _ps2_sys_get_memory_size
    .ent _ps2_sys_get_memory_size
_ps2_sys_get_memory_size:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x7F
    .end _ps2_sys_get_memory_size

    .globl _ps2_sys_gs_put_imr
    .ent _ps2_sys_gs_put_imr
_ps2_sys_gs_put_imr:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x71
    .end _ps2_sys_gs_put_imr

    # KSU/EXL/ERL-aware BIOS syscall dispatcher matching ps2sdk/ee/kernel/src/kernel.S (__syscall).
    # Takes the direct kernel syscall table path whenever KSU==0 OR EXL/ERL is set (never executes
    # `syscall 0` while EXL=1 or ERL=1). Uses caller-saved $t8/$t9 ($24/$25) instead of $k0.
    .globl _ps2_raw_syscall
    .ent _ps2_raw_syscall
_ps2_raw_syscall:
    mfc0    $2, $12
    andi    $24, $2, 0x06
    bnez    $24, 1f
    andi    $2, $2, 0x18
    beqz    $2, 1f
    nop
    syscall 0
    nop
    jr      $31
    nop
1:
    bgez    $3, 2f
    nop
    subu    $3, $0, $3
2:
    sll     $3, $3, 2
    lui     $24, 0x8000
    lhu     $2, 0x02F0($24)
    sll     $2, $2, 16
    lh      $25, 0x02F8($24)
    addu    $2, $2, $25
    addu    $3, $3, $2
    lw      $24, 0($3)
    jr      $24
    nop
    .end _ps2_raw_syscall

    .globl _ps2_sys_add_dmac_handler
    .ent _ps2_sys_add_dmac_handler
_ps2_sys_add_dmac_handler:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x12
    .end _ps2_sys_add_dmac_handler

    .globl _ps2_sys_remove_dmac_handler
    .ent _ps2_sys_remove_dmac_handler
_ps2_sys_remove_dmac_handler:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x13
    .end _ps2_sys_remove_dmac_handler

    .globl _ps2_sys_enable_dmac
    .ent _ps2_sys_enable_dmac
_ps2_sys_enable_dmac:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x16
    .end _ps2_sys_enable_dmac

    .globl _ps2_sys_disable_dmac
    .ent _ps2_sys_disable_dmac
_ps2_sys_disable_dmac:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x17
    .end _ps2_sys_disable_dmac

    .globl _ps2_sys_create_sema
    .ent _ps2_sys_create_sema
_ps2_sys_create_sema:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x40
    .end _ps2_sys_create_sema

    .globl _ps2_sys_delete_sema
    .ent _ps2_sys_delete_sema
_ps2_sys_delete_sema:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x41
    .end _ps2_sys_delete_sema

    .globl _ps2_sys_signal_sema
    .ent _ps2_sys_signal_sema
_ps2_sys_signal_sema:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x42
    .end _ps2_sys_signal_sema

    .globl _ps2_sys_isignal_sema
    .ent _ps2_sys_isignal_sema
_ps2_sys_isignal_sema:
    j       _ps2_raw_syscall
    addiu   $3, $0, -0x43
    .end _ps2_sys_isignal_sema

    .globl _ps2_sys_wait_sema
    .ent _ps2_sys_wait_sema
_ps2_sys_wait_sema:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x44
    .end _ps2_sys_wait_sema

    .globl _ps2_sys_sif_dma_stat
    .ent _ps2_sys_sif_dma_stat
_ps2_sys_sif_dma_stat:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x76
    .end _ps2_sys_sif_dma_stat

    .globl _ps2_sys_sif_set_dma
    .ent _ps2_sys_sif_set_dma
_ps2_sys_sif_set_dma:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x77
    .end _ps2_sys_sif_set_dma

    .globl _ps2_sys_isif_set_dma
    .ent _ps2_sys_isif_set_dma
_ps2_sys_isif_set_dma:
    j       _ps2_raw_syscall
    addiu   $3, $0, -0x77
    .end _ps2_sys_isif_set_dma

    .globl _ps2_sys_sif_set_dchain
    .ent _ps2_sys_sif_set_dchain
_ps2_sys_sif_set_dchain:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x78
    .end _ps2_sys_sif_set_dchain

    .globl _ps2_sys_isif_set_dchain
    .ent _ps2_sys_isif_set_dchain
_ps2_sys_isif_set_dchain:
    j       _ps2_raw_syscall
    addiu   $3, $0, -0x78
    .end _ps2_sys_isif_set_dchain

    .globl _ps2_sys_sif_set_reg
    .ent _ps2_sys_sif_set_reg
_ps2_sys_sif_set_reg:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x79
    .end _ps2_sys_sif_set_reg

    .globl _ps2_sys_sif_get_reg
    .ent _ps2_sys_sif_get_reg
_ps2_sys_sif_get_reg:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x7A
    .end _ps2_sys_sif_get_reg
    "#
);

#[cfg(target_arch = "mips")]
unsafe extern "C" {
    pub(crate) fn _ps2_sys_set_gs_crt(interlaced: i32, mode: i32, frame_mode: i32);
    pub(crate) fn _ps2_sys_flush_cache(op: i32);
    pub(crate) fn _ps2_sys_set_vtlb_refill_handler(cause: i32, handler: usize);
    pub(crate) fn _ps2_sys_set_vcommon_handler(cause: i32, handler: usize);
    pub(crate) fn _ps2_sys_exit(code: i32) -> !;
    pub(crate) fn _ps2_sys_load_exec_ps2(
        filename: *const u8,
        argc: i32,
        argv: *const *const u8,
    ) -> !;
    pub(crate) fn _ps2_sys_get_memory_size() -> i32;
    pub(crate) fn _ps2_sys_gs_put_imr(imr: u64) -> u64;
    pub(crate) fn _ps2_sys_add_dmac_handler(
        channel: i32,
        handler: unsafe extern "C" fn(i32) -> i32,
        next: i32,
    ) -> i32;
    pub(crate) fn _ps2_sys_remove_dmac_handler(channel: i32, handler_id: i32) -> i32;
    pub(crate) fn _ps2_sys_enable_dmac(channel: i32) -> i32;
    pub(crate) fn _ps2_sys_disable_dmac(channel: i32) -> i32;
    pub(crate) fn _ps2_sys_create_sema(sema: *mut EeSemaAttr) -> i32;
    pub(crate) fn _ps2_sys_delete_sema(sema_id: i32) -> i32;
    pub(crate) fn _ps2_sys_signal_sema(sema_id: i32) -> i32;
    pub(crate) fn _ps2_sys_isignal_sema(sema_id: i32) -> i32;
    pub(crate) fn _ps2_sys_wait_sema(sema_id: i32) -> i32;
    pub(crate) fn _ps2_sys_sif_dma_stat(trid: i32) -> i32;
    pub(crate) fn _ps2_sys_sif_set_dma(dmat: *const core::ffi::c_void, count: i32) -> i32;
    pub(crate) fn _ps2_sys_isif_set_dma(dmat: *const core::ffi::c_void, count: i32) -> i32;
    pub(crate) fn _ps2_sys_sif_set_dchain();
    pub(crate) fn _ps2_sys_isif_set_dchain();
    pub(crate) fn _ps2_sys_sif_set_reg(register_num: u32, register_value: i32) -> i32;
    pub(crate) fn _ps2_sys_sif_get_reg(register_num: u32) -> i32;
}
