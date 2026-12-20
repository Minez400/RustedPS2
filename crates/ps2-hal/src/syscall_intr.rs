//! EE COP0 interrupt/barrier helpers, exception vector registration, DMAC handlers & semaphores.

#[cfg(target_arch = "mips")]
use crate::syscall::EeSemaAttr;
#[cfg(target_arch = "mips")]
use crate::syscall_asm::*;

/// Issues an R5900 `SYNC.P` pipeline synchronization barrier.
#[cfg(target_arch = "mips")]
#[inline]
pub fn sync_p() {
    unsafe {
        core::arch::asm!(".word 0x0000040F", "nop", options(nostack));
    }
}

/// Reads EE COP0 `Status` (`$12`).
#[cfg(target_arch = "mips")]
#[inline]
pub fn read_cop0_status() -> u32 {
    let status: u32;
    unsafe {
        core::arch::asm!(
            ".set push",
            ".set noat",
            "mfc0 {0}, $12",
            ".set pop",
            out(reg) status,
            options(nomem, nostack)
        );
    }
    status
}

/// Disables EE maskable interrupts (`DIntr` in `ps2sdk/ee/kernel/src/glue.c`), returning prior state.
#[cfg(target_arch = "mips")]
pub fn disable_interrupts() -> bool {
    let was_enabled = (read_cop0_status() & 0x1_0000) != 0;
    if !was_enabled {
        return false;
    }
    // Single `.set noreorder` loop with explicit `nop` delay slot avoids the R5900 short-loop
    // erratum, and omitting `nomem` guarantees LLVM treats DI as a full memory barrier.
    unsafe {
        core::arch::asm!(
            ".set push",
            ".set noreorder",
            ".set noat",
            "1:",
            ".word 0x42000039", // R5900 DI
            ".word 0x0000040F", // R5900 SYNC.P
            "mfc0 {tmp}, $12",
            "lui {mask}, 1",
            "and {tmp}, {tmp}, {mask}",
            "bne {tmp}, $0, 1b",
            "nop",
            ".set pop",
            tmp = out(reg) _,
            mask = out(reg) _,
            options(nostack)
        );
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    true
}

/// Enables EE maskable interrupts (`EIntr`), returning prior state.
#[cfg(target_arch = "mips")]
pub fn enable_interrupts() -> bool {
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    let was_enabled = (read_cop0_status() & 0x1_0000) != 0;
    unsafe {
        core::arch::asm!(
            ".word 0x42000038", // R5900 EI
            ".word 0x0000040F", // R5900 SYNC.P
            options(nostack)
        );
    }
    was_enabled
}

/// Issues EE kernel `ExitHandler()` sequence (`sync; ei`) before returning from an IRQ callback.
#[cfg(target_arch = "mips")]
#[inline]
pub unsafe fn exit_handler() {
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    unsafe {
        core::arch::asm!(
            "sync",
            ".word 0x42000038", // R5900 EI
            options(nostack)
        );
    }
}

/// Issues an EE `sync` barrier (`EE_SYNC()`).
#[cfg(target_arch = "mips")]
#[inline]
pub fn ee_sync() {
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    unsafe {
        core::arch::asm!("sync", options(nostack));
    }
}

/// Executes 6 NOP instructions safely (padded against R5900 short-loop silicon erratum).
#[cfg(target_arch = "mips")]
#[inline]
pub fn spin_nops() {
    unsafe {
        core::arch::asm!(
            "nop", "nop", "nop", "nop", "nop", "nop",
            options(nomem, nostack)
        );
    }
}

/// Registers an EE Level-1 TLB Refill exception vector handler (`SetVTLBRefillHandler`, `0x0D`).
///
/// # Safety
/// `handler` must point to a valid MIPS R5900 exception trampoline safe to run in Kernel Mode (`EXL=1`).
pub unsafe fn set_vtlb_refill_handler(cause: i32, handler: usize) {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_set_vtlb_refill_handler(cause, handler);
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (cause, handler);
    }
}

/// Registers an EE Level-1 Common exception vector handler (`SetVCommonHandler`, `0x0E`).
///
/// # Safety
/// `handler` must point to a valid MIPS R5900 exception trampoline safe to run in Kernel Mode (`EXL=1`).
pub unsafe fn set_vcommon_handler(cause: i32, handler: usize) {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_set_vcommon_handler(cause, handler);
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (cause, handler);
    }
}

/// Registers a DMAC interrupt handler (`AddDmacHandler`, `0x12`).
///
/// # Safety
/// `handler` must be a valid IRQ callback obeying EE kernel ISR constraints.
#[cfg(target_arch = "mips")]
pub unsafe fn add_dmac_handler(
    channel: i32,
    handler: unsafe extern "C" fn(i32) -> i32,
    next: i32,
) -> i32 {
    unsafe { _ps2_sys_add_dmac_handler(channel, handler, next) }
}

/// Unregisters a DMAC interrupt handler (`RemoveDmacHandler`, `0x13`).
#[cfg(target_arch = "mips")]
pub fn remove_dmac_handler(channel: i32, handler_id: i32) -> i32 {
    unsafe { _ps2_sys_remove_dmac_handler(channel, handler_id) }
}

/// Interrupt-safe `EnableDmac` wrapper (`ps2sdk/ee/kernel/src/glue.c`).
#[cfg(target_arch = "mips")]
pub fn enable_dmac_channel(channel: i32) -> i32 {
    let was_enabled = disable_interrupts();
    let res = unsafe { _ps2_sys_enable_dmac(channel) };
    ee_sync();
    if was_enabled {
        enable_interrupts();
    }
    res
}

/// Interrupt-safe `DisableDmac` wrapper (`ps2sdk/ee/kernel/src/glue.c`).
#[cfg(target_arch = "mips")]
pub fn disable_dmac_channel(channel: i32) -> i32 {
    let was_enabled = disable_interrupts();
    let res = unsafe { _ps2_sys_disable_dmac(channel) };
    ee_sync();
    if was_enabled {
        enable_interrupts();
    }
    res
}

#[cfg(target_arch = "mips")]
pub fn create_sema(sema: &mut EeSemaAttr) -> i32 {
    unsafe { _ps2_sys_create_sema(sema as *mut EeSemaAttr) }
}

#[cfg(target_arch = "mips")]
pub fn delete_sema(sema_id: i32) -> i32 {
    unsafe { _ps2_sys_delete_sema(sema_id) }
}

#[cfg(target_arch = "mips")]
pub fn signal_sema(sema_id: i32) -> i32 {
    unsafe { _ps2_sys_signal_sema(sema_id) }
}

#[cfg(target_arch = "mips")]
pub unsafe fn isignal_sema(sema_id: i32) -> i32 {
    unsafe { _ps2_sys_isignal_sema(sema_id) }
}

#[cfg(target_arch = "mips")]
pub fn wait_sema(sema_id: i32) -> i32 {
    unsafe { _ps2_sys_wait_sema(sema_id) }
}
