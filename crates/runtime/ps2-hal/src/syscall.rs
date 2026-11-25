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

/// Configures the GS PCRTC video signal via EE BIOS syscall `SetGsCrt` (`0x02`).
#[cfg(target_arch = "mips")]
pub fn set_gs_crt(interlaced: bool, mode: VideoMode, frame_mode: bool) {
    let a0 = i32::from(interlaced);
    let a1 = mode as i32;
    let a2 = i32::from(frame_mode);
    unsafe {
        core::arch::asm!(
            "addiu $3, $0, 0x02",
            "syscall 0",
            in("$4") a0,
            in("$5") a1,
            in("$6") a2,
            lateout("$2") _,
            lateout("$3") _,
            options(nostack)
        );
    }
}

/// Flushes EE data/instruction cache via EE BIOS syscall `FlushCache` (`0x64`).
/// Must be called with `CacheOp::WritebackDcache` before starting DMA from cached RAM.
#[cfg(target_arch = "mips")]
pub fn flush_cache(op: CacheOp) {
    let a0 = op as i32;
    unsafe {
        core::arch::asm!(
            "addiu $3, $0, 0x64",
            "syscall 0",
            in("$4") a0,
            lateout("$2") _,
            lateout("$3") _,
            options(nostack)
        );
    }
}

/// Exits back to the PS2 loader / BIOS via syscall `Exit` (`0x04`).
#[cfg(target_arch = "mips")]
pub fn exit(code: i32) -> ! {
    unsafe {
        core::arch::asm!(
            "addiu $3, $0, 0x04",
            "syscall 0",
            in("$4") code,
            options(noreturn)
        );
    }
}
