//! PlayStation 2 Emotion Engine (EE) memory layout & live free-RAM telemetry.
//!
//! Uses real linker symbols defined in `toolchains/linkscripts/ps2_ee.ld`
//! (`__bss_end`, `__heap_start`, `__stack_base`, `__stack_top`) and reads `$sp` (`$29`)
//! on MIPS hardware without any heap allocation.

pub const EE_MAIN_RAM_BYTES: usize = 32 * 1024 * 1024;
pub const EE_DEVKIT_RAM_BYTES: usize = 128 * 1024 * 1024;
pub const EE_USER_RAM_BASE: usize = 0x0010_0000;
pub const EE_SCRATCHPAD_BYTES: usize = 16 * 1024;
pub const EE_SCRATCHPAD_BASE: usize = 0x7000_0000;

/// Returns detected physical EE Main RAM in bytes (`32 MB` retail or `128 MB` DevKit / PCSX2).
#[inline]
pub fn detected_ee_ram_bytes() -> usize {
    crate::syscall::get_memory_size()
}

/// Exact snapshot of Emotion Engine RAM regions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EeMemoryLayout {
    pub bss_end: usize,
    pub heap_start: usize,
    pub stack_base: usize,
    pub stack_top: usize,
    pub stack_ptr: usize,
    pub total_ram_bytes: usize,
}

impl EeMemoryLayout {
    /// Builds a memory layout snapshot from explicit region bounds (useful for host tests).
    #[inline]
    pub const fn from_raw_bounds(
        bss_end: usize,
        heap_start: usize,
        stack_base: usize,
        stack_top: usize,
        stack_ptr: usize,
    ) -> Self {
        let inferred = stack_top.saturating_add(0x100);
        let total_ram_bytes = if inferred > EE_MAIN_RAM_BYTES {
            inferred
        } else {
            EE_MAIN_RAM_BYTES
        };
        Self {
            bss_end,
            heap_start,
            stack_base,
            stack_top,
            stack_ptr,
            total_ram_bytes,
        }
    }

    /// Builds a dynamically sized EE layout from linker heap/stack size plus runtime RAM capacity.
    #[inline]
    pub const fn from_detected_ram(
        bss_end: usize,
        heap_start: usize,
        stack_size: usize,
        total_ram_bytes: usize,
        stack_ptr: usize,
    ) -> Self {
        let total = if total_ram_bytes >= EE_MAIN_RAM_BYTES {
            total_ram_bytes
        } else {
            EE_MAIN_RAM_BYTES
        };
        let stack_top = total.saturating_sub(0x100);
        let stack_base = stack_top.saturating_sub(stack_size);
        Self {
            bss_end,
            heap_start,
            stack_base,
            stack_top,
            stack_ptr,
            total_ram_bytes: total,
        }
    }

    /// Reads the live EE linker boundaries, runtime `GetMemorySize()` (`0x7F`), and `$sp` (`$29`).
    #[inline]
    pub fn current() -> Self {
        #[cfg(target_arch = "mips")]
        {
            unsafe extern "C" {
                static __bss_end: u8;
                static __heap_start: u8;
                static __stack_base: u8;
                static __stack_top: u8;
            }
            let bss_end = core::ptr::addr_of!(__bss_end) as usize;
            let heap_start = core::ptr::addr_of!(__heap_start) as usize;
            let link_stack_base = core::ptr::addr_of!(__stack_base) as usize;
            let link_stack_top = core::ptr::addr_of!(__stack_top) as usize;
            let stack_size = link_stack_top.saturating_sub(link_stack_base);
            let total_ram = detected_ee_ram_bytes();
            let stack_ptr = read_stack_pointer();
            Self::from_detected_ram(bss_end, heap_start, stack_size, total_ram, stack_ptr)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let total_ram = detected_ee_ram_bytes();
            let stack_size = 0x0004_0000usize;
            let bss_end = EE_USER_RAM_BASE + 256 * 1024;
            let stack_top = total_ram - 0x100;
            Self::from_detected_ram(bss_end, bss_end, stack_size, total_ram, stack_top - 4096)
        }
    }

    /// Bytes occupied by static ELF sections (`.text`, `.rodata`, `.vudata`, `.data`, `.bss`).
    #[inline]
    pub const fn static_used_bytes(&self) -> usize {
        self.bss_end.saturating_sub(EE_USER_RAM_BASE)
    }

    /// Configured stack reservation size (`256 KB` in `ps2_ee.ld`).
    #[inline]
    pub const fn stack_total_bytes(&self) -> usize {
        self.stack_top.saturating_sub(self.stack_base)
    }

    /// Live stack bytes currently consumed (`__stack_top - $sp`, clamped on overflow).
    #[inline]
    pub const fn stack_used_bytes(&self) -> usize {
        let total = self.stack_total_bytes();
        let used = self.stack_top.saturating_sub(self.stack_ptr);
        if used > total {
            total
        } else {
            used
        }
    }

    /// Live free bytes remaining inside the reserved stack region (`$sp - __stack_base`).
    #[inline]
    pub const fn stack_free_bytes(&self) -> usize {
        let raw = self.stack_ptr.saturating_sub(self.stack_base);
        let total = self.stack_total_bytes();
        if raw > total {
            total
        } else {
            raw
        }
    }

    /// Dynamic RAM region available between `__heap_start` and `__stack_base`.
    #[inline]
    pub const fn heap_total_bytes(&self) -> usize {
        self.stack_base.saturating_sub(self.heap_start)
    }

    /// Free bytes remaining in dynamic EE RAM given `dynamic_used_bytes` tracked by arenas/pools.
    #[inline]
    pub const fn heap_free_bytes(&self, dynamic_used_bytes: usize) -> usize {
        self.heap_total_bytes().saturating_sub(dynamic_used_bytes)
    }

    /// Total free usable EE RAM (`heap_free + stack_free`), excluding BIOS 1 MB & ELF static sections.
    #[inline]
    pub const fn ee_free_bytes(&self, dynamic_used_bytes: usize) -> usize {
        self.heap_free_bytes(dynamic_used_bytes)
            .saturating_add(self.stack_free_bytes())
    }

    /// Total free usable EE RAM in kilobytes (`KiB`).
    #[inline]
    pub const fn ee_free_kb(&self, dynamic_used_bytes: usize) -> usize {
        self.ee_free_bytes(dynamic_used_bytes) / 1024
    }
}

/// Reads the live MIPS `$29` (`$sp`) stack pointer register on PlayStation 2 EE hardware.
#[inline]
pub fn read_stack_pointer() -> usize {
    #[cfg(target_arch = "mips")]
    {
        let sp: usize;
        // Safety: Reading `$29` (`$sp`) has no memory or side effects.
        unsafe {
            core::arch::asm!(
                ".set push",
                ".set noat",
                "move {0}, $29",
                ".set pop",
                out(reg) sp,
                options(nomem, nostack, preserves_flags),
            );
        }
        sp
    }
    #[cfg(not(target_arch = "mips"))]
    {
        0x01FF_EF00
    }
}
