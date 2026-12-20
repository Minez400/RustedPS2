//! PlayStation 2 Emotion Engine BIOS syscalls (verified against `ps2sdk/ee/kernel/include/syscallnr.h`).

pub use crate::syscall_intr::*;
pub use crate::syscall_thread::*;

#[cfg(target_arch = "mips")]
use crate::syscall_asm::*;

pub const SYS_SET_GS_CRT: u32 = 0x02;
pub const SYS_EXIT: u32 = 0x04;
pub const SYS_LOAD_EXEC_PS2: u32 = 0x06;
pub const SYS_SET_VTLB_REFILL_HANDLER: u32 = 0x0D;
pub const SYS_SET_VCOMMON_HANDLER: u32 = 0x0E;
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
/// EE DMAC non-maskable Bus Error cause (`D_STAT.BEIS`, bit 15).
pub const DMAC_BUS_ERR: i32 = 15;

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

/// Video modes accepted by PS2 EE BIOS syscall `SetGsCrt` (`0x02`).
/// Values match Sony GS hardware & `ps2sdk/ee/graph/src/graph_mode.c`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoMode {
    Ntsc = 0x02,
    Pal = 0x03,
    Vga640_60 = 0x1A,
    Vga640_72 = 0x1B,
    Vga640_75 = 0x1C,
    Vga640_85 = 0x1D,
    Vga800_56 = 0x2A,
    Vga800_60 = 0x2B,
    Vga800_72 = 0x2C,
    Vga800_75 = 0x2D,
    Vga800_85 = 0x2E,
    Vga1024_60 = 0x3B,
    Vga1024_70 = 0x3C,
    Vga1024_75 = 0x3D,
    Vga1024_85 = 0x3E,
    Vga1280_60 = 0x4A,
    Vga1280_75 = 0x4B,
    Dtv480p = 0x50,
    Dtv1080i = 0x51,
    Dtv720p = 0x52,
    Dtv576p = 0x53,
}

/// Cache maintenance operations accepted by `FlushCache` (`0x64`).
/// Note: `WritebackDcache` (`0`) executes `dxwbin` (writes back dirty lines AND invalidates D-Cache);
/// `InvalidateDcache` (`1`) discards dirty D-Cache lines without writeback and must not be used around cached stacks.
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

/// Loads and executes another PS2 ELF binary via EE BIOS syscall `LoadExecPS2` (`0x06`).
/// Passing an empty NUL-terminated path (`b"\0"`) exits cleanly to the PS2 OSDSYS browser.
///
/// # Safety
/// `filename` must point to a valid NUL-terminated C string; if `argc > 0`, `argv` must point to `argc` valid C strings.
#[cfg(target_arch = "mips")]
pub unsafe fn load_exec_ps2(filename: *const u8, argc: i32, argv: *const *const u8) -> ! {
    unsafe { _ps2_sys_load_exec_ps2(filename, argc, argv) }
}

/// Safe wrapper over `LoadExecPS2` (`0x06`) that validates UTF-8 path length (`<= 255` bytes)
/// and rejects interior NUL bytes instead of silently truncating.
#[cfg(target_arch = "mips")]
pub fn load_exec_ps2_path(path: &str) -> Result<core::convert::Infallible, ()> {
    let bytes = path.as_bytes();
    if bytes.len() >= 256 || bytes.contains(&0) {
        return Err(());
    }
    let mut c_path = [0u8; 256];
    c_path[..bytes.len()].copy_from_slice(bytes);
    unsafe { load_exec_ps2(c_path.as_ptr(), 0, core::ptr::null()) }
}

/// Updates GS `IMR` through the EE BIOS `GsPutIMR` (`0x71`) syscall so BIOS shadow state stays synchronized.
#[cfg(target_arch = "mips")]
pub fn gs_put_imr(imr: u64) -> u64 {
    unsafe { _ps2_sys_gs_put_imr(imr) }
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
