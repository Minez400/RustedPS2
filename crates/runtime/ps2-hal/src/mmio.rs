//! Low-level EE MMIO volatile accessors and PS2 memory-space address helpers.

/// EE 16 KB zero-wait-state Scratchpad RAM base address.
pub const SCRATCHPAD_BASE: usize = 0x7000_0000;
/// EE Scratchpad RAM total size in bytes (16 KB = 1024 quadwords).
pub const SCRATCHPAD_SIZE: usize = 16 * 1024;

/// Uncached mirror mask for EE main RAM (bypasses D-Cache).
pub const UNCACHED_MASK: usize = 0x2000_0000;
/// Uncached Accelerated Buffer (UCAB) mask for high-throughput DMA packet writes.
pub const UCAB_MASK: usize = 0x3000_0000;

/// Converts a main EE RAM physical/cached address to its UCAB alias.
#[inline]
pub const fn to_ucab_addr(addr: usize) -> usize {
    (addr & 0x0FFF_FFFF) | UCAB_MASK
}

/// Converts a main EE RAM physical/cached address to its uncached KUSEG mirror (`0x2000_0000`).
/// Bypassing D-Cache ensures CPU reads/writes match IOP/DMAC RAM transfers without stale lines.
#[inline]
pub const fn to_uncached_addr(addr: usize) -> usize {
    (addr & 0x0FFF_FFFF) | UNCACHED_MASK
}

/// Converts a virtual/cached/uncached EE RAM address to a 31-bit physical DMA address.
#[inline]
pub const fn to_dma_phys_addr(addr: usize) -> u32 {
    (addr as u32) & 0x0FFF_FFFF
}

/// Volatile 32-bit MMIO read.
///
/// # Safety
/// `addr` must be a valid 4-byte aligned EE hardware register address.
#[inline]
pub unsafe fn read_u32(addr: usize) -> u32 {
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}

/// Volatile 32-bit MMIO write.
///
/// # Safety
/// `addr` must be a valid 4-byte aligned EE hardware register address.
#[inline]
pub unsafe fn write_u32(addr: usize, value: u32) {
    unsafe { core::ptr::write_volatile(addr as *mut u32, value) }
}

/// Volatile 64-bit MMIO read using a single atomic R5900 `ld` instruction on MIPS.
///
/// # Safety
/// `addr` must be a valid 8-byte aligned GS/EE hardware register address.
#[inline]
pub unsafe fn read_u64(addr: usize) -> u64 {
    #[cfg(target_arch = "mips")]
    unsafe {
        let lo: u32;
        let hi: u32;
        core::arch::asm!(
            ".set push",
            ".set mips3",
            ".set noat",
            "ld {tmp}, 0({addr})",
            "dsrl32 {hi}, {tmp}, 0",
            "sll {lo}, {tmp}, 0",
            ".set pop",
            addr = in(reg) addr,
            tmp = out(reg) _,
            lo = out(reg) lo,
            hi = out(reg) hi,
            options(nostack)
        );
        (lo as u64) | ((hi as u64) << 32)
    }

    #[cfg(not(target_arch = "mips"))]
    unsafe {
        core::ptr::read_volatile(addr as *const u64)
    }
}

/// Volatile 64-bit MMIO write using a single atomic R5900 `sd` instruction on MIPS.
/// Required for PS2 GS privileged registers (`0x1200_0000..=0x1200_1080`), which must not
/// be split into two 32-bit `sw` writes.
///
/// # Safety
/// `addr` must be a valid 8-byte aligned GS/EE hardware register address.
#[inline]
pub unsafe fn write_u64(addr: usize, value: u64) {
    #[cfg(target_arch = "mips")]
    unsafe {
        let lo = value as u32;
        let hi = (value >> 32) as u32;
        core::arch::asm!(
            ".set push",
            ".set mips3",
            ".set noat",
            "dsll32 {t_lo}, {lo}, 0",
            "dsrl32 {t_lo}, {t_lo}, 0",
            "dsll32 {t_hi}, {hi}, 0",
            "or {t_lo}, {t_lo}, {t_hi}",
            "sd {t_lo}, 0({addr})",
            ".set pop",
            addr = in(reg) addr,
            lo = in(reg) lo,
            hi = in(reg) hi,
            t_lo = out(reg) _,
            t_hi = out(reg) _,
            options(nostack)
        );
    }

    #[cfg(not(target_arch = "mips"))]
    unsafe {
        core::ptr::write_volatile(addr as *mut u64, value)
    }
}
