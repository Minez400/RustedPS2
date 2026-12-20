/* Sony PlayStation 2 Emotion Engine (R5900) Bare-Metal Linker Script
 *
 * Memory Map (verified against ps2sdk linkfile & ps2tek):
 *   0x0000_0000 - 0x000F_FFFF : EE Kernel / BIOS reserved (1 MB)
 *   0x0010_0000 - 0x01FF_FFFF : User Main RAM (31 MB available)
 *   0x7000_0000 - 0x7000_3FFF : Scratchpad RAM (16 KB, zero-wait-state)
 */

ENTRY(_start)

MEMORY
{
    RAM  (rwx) : ORIGIN = 0x00100000, LENGTH = 31M
    SPAD (rw)  : ORIGIN = 0x70000000, LENGTH = 16K
}

SECTIONS
{
    .text 0x00100000 : ALIGN(16)
    {
        KEEP(*(.text.startup .text.startup.*))
        *(.text .text.*)
    } > RAM

    .rodata : ALIGN(16)
    {
        *(.rodata .rodata.*)
    } > RAM

    /* 16-byte aligned static DMA packets and VU1 microprograms */
    .vudata : ALIGN(16)
    {
        __vudata_start = .;
        KEEP(*(.vudata .vudata.*))
        . = ALIGN(16);
        __vudata_end = .;
    } > RAM

    .data : ALIGN(16)
    {
        *(.data .data.*)
    } > RAM

    /* Keep linker-synthesized .got inside EE User RAM (never in Scratchpad!) */
    .got : ALIGN(16)
    {
        *(.got .got.*)
    } > RAM

    /* MIPS small-data Global Pointer (_gp) centered over .sdata/.sbss */
    . = ALIGN(16);
    _gp = . + 0x8000;

    .sdata : ALIGN(16)
    {
        *(.sdata .sdata.*)
    } > RAM

    .bss (NOLOAD) : ALIGN(16)
    {
        __bss_start = .;
        *(.sbss .sbss.*)
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(16);
        __bss_end = .;
    } > RAM

    /* End of static image; heap begins here, 16-byte aligned for DMA */
    . = ALIGN(16);
    _end = .;
    __heap_start = .;

    /* Reserve 512 KB stack at top of 32 MB EE RAM (16-byte aligned) */
    __stack_size = 0x00080000;
    __stack_top  = 0x01FFFF00;
    __stack_base = __stack_top - __stack_size;
    __heap_size  = __stack_base - __heap_start;

    /* Scratchpad RAM section (not loaded from ELF) */
    .spad (NOLOAD) : ALIGN(16)
    {
        __spad_start = .;
        *(.spad .spad.*)
        __spad_end = .;
    } > SPAD

    /DISCARD/ :
    {
        *(.eh_frame .eh_frame.*)
        *(.MIPS.abiflags)
        *(.reginfo)
        *(.pdr)
        *(.comment)
        *(.note.*)
    }
}
