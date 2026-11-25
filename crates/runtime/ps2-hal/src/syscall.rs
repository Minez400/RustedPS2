//! PlayStation 2 Emotion Engine BIOS syscalls (verified against `ps2sdk/ee/kernel/include/syscallnr.h`).

pub const SYS_SET_GS_CRT: u32 = 0x02;
pub const SYS_EXIT: u32 = 0x04;
pub const SYS_SETUP_THREAD: u32 = 0x3C;
pub const SYS_SETUP_HEAP: u32 = 0x3D;
pub const SYS_FLUSH_CACHE: u32 = 0x64;

/// Video modes accepted by `SetGsCrt` (`0x02`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoMode {
    Ntsc = 0x02,
    Pal = 0x03,
    Dtv480p = 0x50,
}

/// Cache maintenance operations accepted by `FlushCache` (`0x64`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheOp {
    WritebackDcache = 0,
    InvalidateDcache = 1,
    InvalidateIcache = 2,
    InvalidateBoth = 3,
}

// Out-of-line MIPS `extern "C"` syscall trampolines (matching `ps2sdk/ee/kernel/src/syscalls.S`).
// Calling these via standard `extern "C"` guarantees LLVM respects the full MIPS `o32` caller-saved
// clobber set (`$1..$15`, `$24`, `$25`, `$31`, `$f0..$f19`, `hi`/`lo`) across EE BIOS syscalls.
#[cfg(target_arch = "mips")]
core::arch::global_asm!(
    r#"
    .section .text, "ax", @progbits
    .set noreorder
    .set noat

    .globl _ps2_sys_set_gs_crt
    .ent _ps2_sys_set_gs_crt
_ps2_sys_set_gs_crt:
    addiu   $3, $0, 0x02
    syscall 0
    nop
    jr      $31
    nop
    .end _ps2_sys_set_gs_crt

    .globl _ps2_sys_flush_cache
    .ent _ps2_sys_flush_cache
_ps2_sys_flush_cache:
    addiu   $3, $0, 0x64
    syscall 0
    nop
    jr      $31
    nop
    .end _ps2_sys_flush_cache

    .globl _ps2_sys_exit
    .ent _ps2_sys_exit
_ps2_sys_exit:
    addiu   $3, $0, 0x04
    syscall 0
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
    "#
);

#[cfg(target_arch = "mips")]
unsafe extern "C" {
    fn _ps2_sys_set_gs_crt(interlaced: i32, mode: i32, frame_mode: i32);
    fn _ps2_sys_flush_cache(op: i32);
    fn _ps2_sys_exit(code: i32) -> !;
}

/// Configures the GS PCRTC video signal via EE BIOS syscall `SetGsCrt` (`0x02`).
#[cfg(target_arch = "mips")]
pub fn set_gs_crt(interlaced: bool, mode: VideoMode, frame_mode: bool) {
    unsafe {
        _ps2_sys_set_gs_crt(i32::from(interlaced), mode as i32, i32::from(frame_mode));
    }
}

/// Flushes EE data/instruction cache via EE BIOS syscall `FlushCache` (`0x64`).
/// Must be called with `CacheOp::WritebackDcache` before starting DMA from cached RAM.
#[cfg(target_arch = "mips")]
pub fn flush_cache(op: CacheOp) {
    unsafe {
        _ps2_sys_flush_cache(op as i32);
    }
}

/// Exits back to the PS2 loader / BIOS via syscall `Exit` (`0x04`).
#[cfg(target_arch = "mips")]
pub fn exit(code: i32) -> ! {
    unsafe { _ps2_sys_exit(code) }
}
