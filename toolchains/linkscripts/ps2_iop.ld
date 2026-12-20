/* RustedPS2 PlayStation 2 IOP (MIPS R3000A) Relocatable Module Linker Script
 *
 * Links an IOP module at base virtual address 0x0000_0000 with preserved SHT_REL
 * tables (`--emit-relocs`) so `ps2-irx` can package a final relocatable `.irx`
 * executable for the PlayStation 2 ROM0 module loader.
 */

ENTRY(_start)

SECTIONS
{
    . = 0x00000000;

    .text 0x00000000 : ALIGN(16)
    {
        __text_start = .;
        KEEP(*(.iop.export .iop.export.*))
        KEEP(*(.text.startup .text.startup.*))
        *(.text .text.*)
        . = ALIGN(4);
        KEEP(*(.iop.import .iop.import.*))
        . = ALIGN(16);
        __text_end = .;
    }

    .rodata : ALIGN(16)
    {
        __rodata_start = .;
        *(.rodata .rodata.*)
        . = ALIGN(16);
        __rodata_end = .;
    }

    .data : ALIGN(16)
    {
        __data_start = .;
        KEEP(*(.iop.modid .iop.modid.*))
        *(.data .data.*)
        *(.sdata .sdata.*)
        *(.got .got.*)
        . = ALIGN(16);
        __data_end = .;
    }

    _gp = . + 0x7FF0;

    .bss (NOLOAD) : ALIGN(16)
    {
        __bss_start = .;
        *(.sbss .sbss.*)
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(16);
        __bss_end = .;
    }

    /DISCARD/ :
    {
        *(.eh_frame .eh_frame.*)
        *(.MIPS.abiflags)
        *(.reginfo)
        *(.pdr)
        *(.comment)
        *(.note.*)
        *(.gnu.attributes)
        *(.mdebug.*)
    }
}
