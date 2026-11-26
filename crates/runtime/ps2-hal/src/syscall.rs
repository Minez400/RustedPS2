//! PlayStation 2 Emotion Engine BIOS syscalls (verified against `ps2sdk/ee/kernel/include/syscallnr.h`).

pub const SYS_SET_GS_CRT: u32 = 0x02;
pub const SYS_EXIT: u32 = 0x04;
pub const SYS_ADD_DMAC_HANDLER: u32 = 0x12;
pub const SYS_REMOVE_DMAC_HANDLER: u32 = 0x13;
pub const SYS_ENABLE_DMAC: u32 = 0x16;
pub const SYS_DISABLE_DMAC: u32 = 0x17;
pub const SYS_SETUP_THREAD: u32 = 0x3C;
pub const SYS_SETUP_HEAP: u32 = 0x3D;
pub const SYS_CREATE_SEMA: u32 = 0x40;
pub const SYS_DELETE_SEMA: u32 = 0x41;
pub const SYS_SIGNAL_SEMA: u32 = 0x42;
pub const SYS_WAIT_SEMA: u32 = 0x44;
pub const SYS_FLUSH_CACHE: u32 = 0x64;
pub const SYS_SIF_DMA_STAT: u32 = 0x76;
pub const SYS_SIF_SET_DMA: u32 = 0x77;
pub const SYS_SIF_SET_DCHAIN: u32 = 0x78;
pub const SYS_SIF_SET_REG: u32 = 0x79;
pub const SYS_SIF_GET_REG: u32 = 0x7A;
pub const SYS_GET_MEMORY_SIZE: u32 = 0x7F;

/// EE DMAC channel ID for IOP -> EE SIF transfers (`DMAC_SIF0`).
pub const DMAC_SIF0: i32 = 5;

/// EE BIOS SIF registers (`sifdma.h`).
pub const SIF_REG_MAINADDR: u32 = 1;
pub const SIF_REG_SUBADDR: u32 = 2;
pub const SIF_REG_MSFLAG: u32 = 3;
pub const SIF_REG_SMFLAG: u32 = 4;
pub const SIF_SYSREG_SUBADDR: u32 = 0x8000_0000;
pub const SIF_SYSREG_MAINADDR: u32 = 0x8000_0001;
pub const SIF_SYSREG_RPCINIT: u32 = 0x8000_0002;

/// EE kernel semaphore creation descriptor (`t_ee_sema` in `kernel.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EeSemaAttr {
    pub count: i32,
    pub max_count: i32,
    pub init_count: i32,
    pub wait_threads: i32,
    pub attr: u32,
    pub option: u32,
}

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

    .globl _ps2_sys_get_memory_size
    .ent _ps2_sys_get_memory_size
_ps2_sys_get_memory_size:
    addiu   $3, $0, 0x7F
    syscall 0
    nop
    jr      $31
    nop
    .end _ps2_sys_get_memory_size

    # KSU-aware BIOS syscall dispatcher matching ps2sdk/ee/kernel/src/kernel.S (__syscall).
    # Uses caller-saved $t8/$t9 ($24/$25) instead of $k0 ($26) to stay safe against interrupts.
    .globl _ps2_raw_syscall
    .ent _ps2_raw_syscall
_ps2_raw_syscall:
    mfc0    $2, $12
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
    fn _ps2_sys_set_gs_crt(interlaced: i32, mode: i32, frame_mode: i32);
    fn _ps2_sys_flush_cache(op: i32);
    fn _ps2_sys_exit(code: i32) -> !;
    fn _ps2_sys_get_memory_size() -> i32;
    fn _ps2_sys_add_dmac_handler(
        channel: i32,
        handler: unsafe extern "C" fn(i32) -> i32,
        next: i32,
    ) -> i32;
    fn _ps2_sys_remove_dmac_handler(channel: i32, handler_id: i32) -> i32;
    fn _ps2_sys_enable_dmac(channel: i32) -> i32;
    fn _ps2_sys_disable_dmac(channel: i32) -> i32;
    fn _ps2_sys_create_sema(sema: *mut EeSemaAttr) -> i32;
    fn _ps2_sys_delete_sema(sema_id: i32) -> i32;
    fn _ps2_sys_signal_sema(sema_id: i32) -> i32;
    fn _ps2_sys_isignal_sema(sema_id: i32) -> i32;
    fn _ps2_sys_wait_sema(sema_id: i32) -> i32;
    fn _ps2_sys_sif_dma_stat(trid: i32) -> i32;
    fn _ps2_sys_sif_set_dma(dmat: *const core::ffi::c_void, count: i32) -> i32;
    fn _ps2_sys_isif_set_dma(dmat: *const core::ffi::c_void, count: i32) -> i32;
    fn _ps2_sys_sif_set_dchain();
    fn _ps2_sys_isif_set_dchain();
    fn _ps2_sys_sif_set_reg(register_num: u32, register_value: i32) -> i32;
    fn _ps2_sys_sif_get_reg(register_num: u32) -> i32;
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

/// Queries physical EE RDRAM capacity in bytes via BIOS syscall `GetMemorySize` (`0x7F`).
/// Returns `32 MB` (`0x0200_0000`) on retail consoles and `128 MB` (`0x0800_0000`) in PCSX2 DevKit mode.
pub fn get_memory_size() -> usize {
    #[cfg(target_arch = "mips")]
    {
        let raw = unsafe { _ps2_sys_get_memory_size() };
        if raw >= (32 * 1024 * 1024) as i32 {
            raw as usize
        } else {
            32 * 1024 * 1024
        }
    }
    #[cfg(not(target_arch = "mips"))]
    {
        32 * 1024 * 1024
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
    loop {
        unsafe {
            core::arch::asm!(
                ".word 0x42000039", // R5900 DI
                ".word 0x0000040F", // R5900 SYNC.P
                options(nomem, nostack)
            );
        }
        if (read_cop0_status() & 0x1_0000) == 0 {
            break;
        }
    }
    true
}

/// Enables EE maskable interrupts (`EIntr`), returning prior state.
#[cfg(target_arch = "mips")]
pub fn enable_interrupts() -> bool {
    let was_enabled = (read_cop0_status() & 0x1_0000) != 0;
    unsafe {
        core::arch::asm!(
            ".word 0x42000038", // R5900 EI
            ".word 0x0000040F", // R5900 SYNC.P
            options(nomem, nostack)
        );
    }
    was_enabled
}

/// Issues EE kernel `ExitHandler()` sequence (`sync; ei`) before returning from an IRQ callback.
#[cfg(target_arch = "mips")]
#[inline]
pub unsafe fn exit_handler() {
    unsafe {
        core::arch::asm!(
            "sync",
            ".word 0x42000038", // R5900 EI
            options(nomem, nostack)
        );
    }
}

/// Issues an EE `sync` barrier (`EE_SYNC()`).
#[cfg(target_arch = "mips")]
#[inline]
pub fn ee_sync() {
    unsafe {
        core::arch::asm!("sync", options(nomem, nostack));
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

/// Registers a DMAC interrupt handler (`AddDmacHandler`, `0x12`).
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

#[cfg(target_arch = "mips")]
pub fn sif_dma_stat(trid: i32) -> i32 {
    unsafe { _ps2_sys_sif_dma_stat(trid) }
}

#[cfg(target_arch = "mips")]
pub unsafe fn sif_set_dma(dmat: *const core::ffi::c_void, count: i32) -> i32 {
    unsafe { _ps2_sys_sif_set_dma(dmat, count) }
}

#[cfg(target_arch = "mips")]
pub unsafe fn isif_set_dma(dmat: *const core::ffi::c_void, count: i32) -> i32 {
    unsafe { _ps2_sys_isif_set_dma(dmat, count) }
}

#[cfg(target_arch = "mips")]
pub fn sif_set_dchain() {
    unsafe { _ps2_sys_sif_set_dchain() }
}

#[cfg(target_arch = "mips")]
pub unsafe fn isif_set_dchain() {
    unsafe { _ps2_sys_isif_set_dchain() }
}

#[cfg(target_arch = "mips")]
pub fn sif_set_reg(reg: u32, val: i32) -> i32 {
    unsafe { _ps2_sys_sif_set_reg(reg, val) }
}

#[cfg(target_arch = "mips")]
pub fn sif_get_reg(reg: u32) -> i32 {
    unsafe { _ps2_sys_sif_get_reg(reg) }
}
