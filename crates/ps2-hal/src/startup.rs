//! Bare-metal PlayStation 2 EE `crt0` startup routine (`_start` at `0x0010_0000`).
//!
//! Initializes `$gp`, clears `.bss` (padded to avoid the R5900 short-loop silicon erratum),
//! invokes EE kernel `SetupThread` (`0x3C`), `SetupHeap` (`0x3D`), and `FlushCache(0)` (`0x64`),
//! then transfers control to `extern "C" fn ps2_main() -> !`.

#[cfg(target_arch = "mips")]
core::arch::global_asm!(
    r#"
    .section .text.startup, "ax", @progbits
    .set noreorder
    .set noat
    .globl _start
    .ent _start
_start:
    # Clear .bss (__bss_start .. __bss_end). Padded to > 6 instructions to avoid R5900 short-loop bug.
    la      $8, __bss_start
    la      $9, __bss_end
1:
    sltu    $10, $8, $9
    beq     $10, $0, 2f
    nop
    sw      $0, 0($8)
    addiu   $8, $8, 4
    nop
    nop
    nop
    j       1b
    nop
2:
    # SetupThread(gp=_gp, stack=-1 [top of EE RAM], stack_size=__stack_size, args=_ps2_args, root=_root)
    la      $4, _gp
    addiu   $5, $0, -1
    la      $6, __stack_size
    la      $7, _ps2_args
    la      $8, _ps2_root_exit
    move    $28, $4
    addiu   $3, $0, 0x3C
    syscall 0
    nop
    move    $29, $2

    # Query total physical EE RDRAM via GetMemorySize (0x7F): 32 MB or 128 MB (DevKit / PCSX2)
    addiu   $3, $0, 0x7F
    syscall 0
    nop
    li      $8, 0x02000000
    sltu    $9, $2, $8
    beq     $9, $0, 3f
    nop
    move    $2, $8
3:
    la      $6, __stack_size
    addiu   $7, $2, -0x100
    subu    $7, $7, $6
    la      $4, __heap_start
    subu    $5, $7, $4

    # SetupHeap(heap_start=__heap_start, heap_size=computed_above)
    addiu   $3, $0, 0x3D
    syscall 0
    nop

    # FlushCache(WRITEBACK_DCACHE = 0)
    move    $4, $0
    addiu   $3, $0, 0x64
    syscall 0
    nop

    # Jump into Rust entry point
    jal     ps2_main
    nop

_ps2_root_exit:
    move    $4, $0
    addiu   $3, $0, 0x04
    syscall 0
    nop
3:
    nop
    nop
    nop
    nop
    nop
    nop
    j       3b
    nop
    .end _start

    .section .bss
    .balign 16
_ps2_args:
    .space 384
    .previous
    "#
);
