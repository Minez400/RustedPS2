//! High-level `System`, `Timer`, `Thread`, and `IOP` APIs for PlayStation 2 (`ps2::system`).

use crate::api;

pub use ps2_hal::syscall::{machine_type, reset_ee, EeThreadAttr, EeThreadStatus};
pub use ps2_hal::system::{cpu_info, ee_ram_bytes, read_cop0_count, read_cop0_prid, EeCpuInfo, RomMachineKind, RomRegion, RomVersion};
pub use ps2_hal::thread::{
    current_thread_id, sleep_current_thread, yield_ready_queue, Ps2Mutex, Ps2MutexGuard, Semaphore,
    ThreadError, ThreadHandle, ThreadStack, DEFAULT_THREAD_PRIORITY, MIN_THREAD_STACK_BYTES,
};
pub use ps2_hal::timer::TimerClock;
pub use ps2_hal::timer_ext::{TimerChannel, HwTimer as Timer};
pub use ps2_io::iop::{
    format_udnl_reboot_args, IopManager, IopModuleRecord, DEFAULT_CORE_IRX_PATHS,
};
pub use ps2_io::rtc::Ps2DateTime;
pub use ps2_io::sif_rpc::SifError;

#[cfg(target_arch = "mips")]
pub use ps2_io::iop::hw as iop;

/// PlayStation 2 system inspection & hardware control namespace (`ps2::system::System`).
pub struct System;

/// Compile-time 16-byte aligned bundle of RustedPS2's 7 native pure-Rust IOP drivers
/// produced by [`crate::embed_core_irx!`].
#[derive(Clone, Copy, Debug, Default)]
pub struct CoreIrxBundle<'a> {
    pub rps2_core: Option<&'a [u8]>,
    pub rps2_audio: Option<&'a [u8]>,
    pub rps2_dev9: Option<&'a [u8]>,
    pub rps2_smap: Option<&'a [u8]>,
    pub rps2_ips: Option<&'a [u8]>,
    pub rps2_ata: Option<&'a [u8]>,
    pub rps2_usb: Option<&'a [u8]>,
}

impl CoreIrxBundle<'_> {
    pub const EMPTY: Self = Self {
        rps2_core: None,
        rps2_audio: None,
        rps2_dev9: None,
        rps2_smap: None,
        rps2_ips: None,
        rps2_ata: None,
        rps2_usb: None,
    };
}

impl System {
    #[inline]
    pub fn ram_bytes() -> usize {
        ee_ram_bytes()
    }

    #[inline]
    pub fn ram_mb() -> usize {
        ee_ram_bytes() / (1024 * 1024)
    }

    #[inline]
    pub fn free_ram_kb() -> usize {
        api::free_ram_kb()
    }

    #[inline]
    pub fn cpu_info() -> EeCpuInfo {
        cpu_info()
    }

    #[inline]
    pub fn cpu_ticks() -> u32 {
        read_cop0_count()
    }

    #[inline]
    pub fn machine_type() -> i32 {
        machine_type()
    }

    #[inline]
    pub fn thread_id() -> i32 {
        current_thread_id()
    }

    #[inline]
    pub fn sleep_thread() {
        sleep_current_thread();
    }

    #[inline]
    pub fn yield_thread(priority: i32) {
        yield_ready_queue(priority);
    }

    /// Returns accumulated uptime in milliseconds since `#[ps2::main]` started (`0` outside runtime).
    #[inline]
    pub fn uptime_ms() -> u64 {
        crate::rt::uptime_micros() / 1_000
    }

    /// Returns accumulated uptime in whole seconds since `#[ps2::main]` started (`0` outside runtime).
    #[inline]
    pub fn uptime_secs() -> u64 {
        crate::rt::uptime_micros() / 1_000_000
    }

    pub fn romver() -> Result<RomVersion, SifError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::iop::hw::read_romver()
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Err(SifError::IopNotReady)
        }
    }

    pub fn load_irx(path: &str, args: &str) -> Result<i32, SifError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::iop::hw::load_module_path(path, args)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (path, args);
            Err(SifError::IopNotReady)
        }
    }

    pub fn load_irx_buffer(irx_bytes: &[u8], args: &str) -> Result<i32, SifError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::iop::hw::load_module_buffer(irx_bytes, args)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (irx_bytes, args);
            Err(SifError::IopNotReady)
        }
    }

    pub fn reboot_iop(img_path: Option<&str>) -> Result<(), SifError> {
        #[cfg(target_arch = "mips")]
        {
            match img_path {
                Some(path) => ps2_io::iop::hw::reboot_udnl(path),
                None => ps2_io::iop::hw::reset_and_sync("", 0),
            }
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = img_path;
            Err(SifError::IopNotReady)
        }
    }

    /// Reads the PlayStation 2 battery-backed Real-Time Clock (`year`, `month`, `day`, `hour`, `minute`, `second`).
    #[inline]
    pub fn clock() -> Option<Ps2DateTime> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::rtc::hw::read_rtc().ok()
        }
        #[cfg(not(target_arch = "mips"))]
        {
            None
        }
    }

    /// Loads and executes another PlayStation 2 `.elf` binary via `LoadExecPS2` (`0x06`).
    /// Panics if `path` exceeds 255 bytes or contains interior NUL bytes (never silently truncates).
    /// Example paths: `"mc0:/BOOT/BOOT.ELF"`, `"mass:/APP.ELF"`, `"host:hello-ps2.elf"`.
    pub fn load_elf(path: &str) -> ! {
        #[cfg(target_arch = "mips")]
        {
            ps2_hal::syscall::flush_cache(ps2_hal::syscall::CacheOp::WritebackDcache);
            match ps2_hal::syscall::load_exec_ps2_path(path) {
                Ok(never) => match never {},
                Err(()) => panic!("System::load_elf: invalid or overly long ELF path (>= 256 bytes)"),
            }
        }
        #[cfg(not(target_arch = "mips"))]
        {
            panic!("System::load_elf({path}) is only executable on PS2 hardware")
        }
    }

    /// Exits cleanly back to the PlayStation 2 OSDSYS browser (`LoadExecPS2("", 0, NULL)`).
    #[inline]
    pub fn exit_to_browser() -> ! {
        Self::load_elf("")
    }

    #[inline]
    pub fn exit(code: i32) -> ! {
        #[cfg(target_arch = "mips")]
        {
            ps2_hal::syscall::exit(code)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            panic!("System::exit({code}) is only executable on PS2 hardware")
        }
    }
}
