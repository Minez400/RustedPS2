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

/// Volatile 64-bit MMIO read (used for GS privileged registers).
///
/// # Safety
/// `addr` must be a valid 8-byte aligned GS/EE hardware register address.
#[inline]
pub unsafe fn read_u64(addr: usize) -> u64 {
    unsafe { core::ptr::read_volatile(addr as *const u64) }
}

/// Volatile 64-bit MMIO write (used for GS privileged registers).
///
/// # Safety
/// `addr` must be a valid 8-byte aligned GS/EE hardware register address.
#[inline]
pub unsafe fn write_u64(addr: usize, value: u64) {
    unsafe { core::ptr::write_volatile(addr as *mut u64, value) }
}
