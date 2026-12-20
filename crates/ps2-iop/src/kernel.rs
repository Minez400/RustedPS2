//! Typed IOP kernel service descriptors and opt-in ROM0 import macros.
//!
//! Each resident kernel library is opted into individually (`use_loadcore!`, `use_thbase!`, etc.)
//! so minimal drivers embed only the import stubs they actually call.

use core::ffi::c_void;

/// Thread creation attribute flag for C/Rust ABI threads.
pub const TH_ATTR_C: u32 = 0x0200_0000;
/// Semaphore attribute flag for FIFO wait queue ordering.
pub const SEMA_ATTR_FIFO: u32 = 0x0000;
/// Semaphore attribute flag for priority wait queue ordering.
pub const SEMA_ATTR_PRIO: u32 = 0x0001;
/// Allocation mode for `alloc_sys_memory`: lowest available block.
pub const ALLOC_FIRST: i32 = 0;
/// Allocation mode for `alloc_sys_memory`: highest available block.
pub const ALLOC_LAST: i32 = 1;
/// Allocation mode for `alloc_sys_memory`: fixed address.
pub const ALLOC_ADDR: i32 = 2;

/// IOP thread creation descriptor passed to `create_thread`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct IopThreadParam {
    pub attr: u32,
    pub option: u32,
    pub entry: extern "C" fn(*mut c_void),
    pub stack_size: i32,
    pub priority: i32,
}

/// IOP semaphore creation descriptor passed to `create_sema`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IopSemaParam {
    pub attr: u32,
    pub option: u32,
    pub initial: i32,
    pub max: i32,
}

/// 64-bit IOP kernel monotonic system clock (ticks at ~36.864 MHz).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IopSysClock {
    pub lo: u32,
    pub hi: u32,
}

impl IopSysClock {
    #[inline]
    pub const fn as_u64(self) -> u64 {
        ((self.hi as u64) << 32) | (self.lo as u64)
    }
}

/// Single DMA transfer entry passed to `sif_set_dma`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SifDmaTransfer {
    pub src: *mut c_void,
    pub dest: *mut c_void,
    pub size: i32,
    pub attr: i32,
}

/// Opaque 16-byte aligned kernel storage for an IOP SIF RPC server descriptor.
#[repr(C, align(16))]
pub struct SifRpcServerSlot {
    raw: [u32; 20],
}

impl SifRpcServerSlot {
    pub const fn zeroed() -> Self {
        Self { raw: [0; 20] }
    }

    #[inline]
    pub fn as_mut_ptr(&mut self) -> *mut c_void {
        self.raw.as_mut_ptr().cast()
    }
}

/// Opaque 16-byte aligned kernel storage for an IOP SIF RPC dispatch queue.
#[repr(C, align(16))]
pub struct SifRpcQueueSlot {
    raw: [u32; 8],
}

impl SifRpcQueueSlot {
    pub const fn zeroed() -> Self {
        Self { raw: [0; 8] }
    }

    #[inline]
    pub fn as_mut_ptr(&mut self) -> *mut c_void {
        self.raw.as_mut_ptr().cast()
    }
}

/// Signature of an IOP SIF RPC request callback.
pub type SifRpcCallback = extern "C" fn(func_id: i32, data: *mut c_void, size: i32) -> *mut c_void;

/// Signature of an IOP hardware interrupt service callback (returns `1` to keep enabled).
pub type IopIrqCallback = extern "C" fn(arg: *mut c_void) -> i32;

/// Imports resident `loadcore` cache & library registration routines.
#[macro_export]
macro_rules! use_loadcore {
    () => {
        pub mod loadcore {
            use core::ffi::c_void;
            $crate::iop_import_lib!(
                lib = "loadcore",
                version = 0x0101,
                ascii8 = "loadcore",
                fns = [
                    4 => pub fn flush_icache();
                    5 => pub fn flush_dcache();
                    6 => pub fn register_library_entries(exports: *const c_void) -> i32;
                    7 => pub fn release_library_entries(exports: *const c_void) -> i32;
                ]
            );
        }
    };
}

/// Imports resident `sysmem` memory allocation and heap inspection routines.
#[macro_export]
macro_rules! use_sysmem {
    () => {
        pub mod sysmem {
            use core::ffi::c_void;
            $crate::iop_import_lib!(
                lib = "sysmem",
                version = 0x0101,
                ascii8 = "sysmem\\0\\0",
                fns = [
                    4 => pub fn alloc_sys_memory(mode: i32, size: i32, ptr: *mut c_void) -> *mut c_void;
                    5 => pub fn free_sys_memory(ptr: *mut c_void) -> i32;
                    6 => pub fn query_mem_size() -> u32;
                    7 => pub fn query_max_free_mem_size() -> u32;
                    8 => pub fn query_total_free_mem_size() -> u32;
                ]
            );
        }
    };
}

/// Imports resident `intrman` interrupt masking and IRQ handler registration routines.
#[macro_export]
macro_rules! use_intrman {
    () => {
        pub mod intrman {
            use core::ffi::c_void;
            use $crate::kernel::IopIrqCallback;
            $crate::iop_import_lib!(
                lib = "intrman",
                version = 0x0102,
                ascii8 = "intrman\\0",
                fns = [
                    4 => pub fn register_intr_handler(irq: i32, mode: i32, handler: IopIrqCallback, arg: *mut c_void) -> i32;
                    5 => pub fn release_intr_handler(irq: i32) -> i32;
                    6 => pub fn enable_intr(irq: i32) -> i32;
                    7 => pub fn disable_intr(irq: i32, res: *mut i32) -> i32;
                    17 => pub fn cpu_suspend_intr(state: *mut i32) -> i32;
                    18 => pub fn cpu_resume_intr(state: i32) -> i32;
                    23 => pub fn query_intr_context() -> i32;
                ]
            );

            /// Zero-sized [`ps2_iop::sync::IrqController`] backed by `intrman::cpu_suspend_intr`/`cpu_resume_intr`.
            pub struct IrqCtrl;

            impl $crate::sync::IrqController for IrqCtrl {
                #[inline]
                fn with_irq_disabled<R>(f: impl FnOnce() -> R) -> R {
                    #[cfg(target_arch = "mips")]
                    {
                        struct ResumeGuard(i32);
                        impl Drop for ResumeGuard {
                            #[inline]
                            fn drop(&mut self) {
                                unsafe {
                                    let _ = cpu_resume_intr(self.0);
                                }
                            }
                        }
                        let mut state = 0i32;
                        unsafe {
                            let _ = cpu_suspend_intr(&mut state);
                        }
                        let _guard = ResumeGuard(state);
                        f()
                    }
                    #[cfg(not(target_arch = "mips"))]
                    {
                        f()
                    }
                }
            }
        }
    };
}

/// Internal helper mapping individual `thbase` routine names to IOP stub entries.
#[doc(hidden)]
#[macro_export]
macro_rules! __thbase_collect {
    (@acc [$($out:tt)*] ) => {
        $crate::iop_import_lib!(
            lib = "thbase",
            version = 0x0101,
            ascii8 = "thbase\\0\\0",
            fns = [ $($out)* ]
        );
    };
    (@acc [$($out:tt)*] create_thread $(, $($rest:tt)*)?) => {
        $crate::__thbase_collect!(@acc [$($out)* 4 => pub fn create_thread(param: *const IopThreadParam) -> i32;] $($($rest)*)?);
    };
    (@acc [$($out:tt)*] delete_thread $(, $($rest:tt)*)?) => {
        $crate::__thbase_collect!(@acc [$($out)* 5 => pub fn delete_thread(thid: i32) -> i32;] $($($rest)*)?);
    };
    (@acc [$($out:tt)*] start_thread $(, $($rest:tt)*)?) => {
        $crate::__thbase_collect!(@acc [$($out)* 6 => pub fn start_thread(thid: i32, arg: *mut c_void) -> i32;] $($($rest)*)?);
    };
    (@acc [$($out:tt)*] exit_thread $(, $($rest:tt)*)?) => {
        $crate::__thbase_collect!(@acc [$($out)* 8 => pub fn exit_thread() -> i32;] $($($rest)*)?);
    };
    (@acc [$($out:tt)*] exit_delete_thread $(, $($rest:tt)*)?) => {
        $crate::__thbase_collect!(@acc [$($out)* 9 => pub fn exit_delete_thread() -> i32;] $($($rest)*)?);
    };
    (@acc [$($out:tt)*] get_thread_id $(, $($rest:tt)*)?) => {
        $crate::__thbase_collect!(@acc [$($out)* 20 => pub fn get_thread_id() -> i32;] $($($rest)*)?);
    };
    (@acc [$($out:tt)*] sleep_thread $(, $($rest:tt)*)?) => {
        $crate::__thbase_collect!(@acc [$($out)* 24 => pub fn sleep_thread() -> i32;] $($($rest)*)?);
    };
    (@acc [$($out:tt)*] wakeup_thread $(, $($rest:tt)*)?) => {
        $crate::__thbase_collect!(@acc [$($out)* 25 => pub fn wakeup_thread(thid: i32) -> i32;] $($($rest)*)?);
    };
    (@acc [$($out:tt)*] i_wakeup_thread $(, $($rest:tt)*)?) => {
        $crate::__thbase_collect!(@acc [$($out)* 26 => pub fn i_wakeup_thread(thid: i32) -> i32;] $($($rest)*)?);
    };
    (@acc [$($out:tt)*] delay_thread $(, $($rest:tt)*)?) => {
        $crate::__thbase_collect!(@acc [$($out)* 33 => pub fn delay_thread(usec: i32) -> i32;] $($($rest)*)?);
    };
    (@acc [$($out:tt)*] get_system_time $(, $($rest:tt)*)?) => {
        $crate::__thbase_collect!(@acc [$($out)* 34 => pub fn get_system_time(clock: *mut IopSysClock) -> i32;] $($($rest)*)?);
    };
}

/// Imports resident `thbase` thread lifecycle, sleep/wakeup, and clock routines.
///
/// Invoke `use_thbase!()` for the full table, or `use_thbase!(create_thread, start_thread, delay_thread)`
/// to emit only the specific IOP import stubs your driver actually calls (shrinking `.irx` size).
#[macro_export]
macro_rules! use_thbase {
    () => {
        $crate::use_thbase!(
            create_thread,
            delete_thread,
            start_thread,
            exit_thread,
            exit_delete_thread,
            get_thread_id,
            sleep_thread,
            wakeup_thread,
            i_wakeup_thread,
            delay_thread,
            get_system_time
        );
    };
    ($($fn_name:ident),+ $(,)?) => {
        pub mod thbase {
            #[allow(unused_imports)]
            use core::ffi::c_void;
            #[allow(unused_imports)]
            use $crate::kernel::{IopSysClock, IopThreadParam};
            $crate::__thbase_collect!(@acc [] $($fn_name),+);
        }
    };
}

/// Imports resident `thsemap` semaphore synchronization routines.
#[macro_export]
macro_rules! use_thsemap {
    () => {
        pub mod thsemap {
            use $crate::kernel::IopSemaParam;
            $crate::iop_import_lib!(
                lib = "thsemap",
                version = 0x0102,
                ascii8 = "thsemap\\0",
                fns = [
                    4 => pub fn create_sema(param: *const IopSemaParam) -> i32;
                    5 => pub fn delete_sema(semid: i32) -> i32;
                    6 => pub fn signal_sema(semid: i32) -> i32;
                    7 => pub fn i_signal_sema(semid: i32) -> i32;
                    8 => pub fn wait_sema(semid: i32) -> i32;
                    9 => pub fn poll_sema(semid: i32) -> i32;
                ]
            );
        }
    };
}

/// Imports resident `sifman` low-level SIF DMA transfer routines.
#[macro_export]
macro_rules! use_sifman {
    () => {
        pub mod sifman {
            use $crate::kernel::SifDmaTransfer;
            $crate::iop_import_lib!(
                lib = "sifman",
                version = 0x0101,
                ascii8 = "sifman\\0\\0",
                fns = [
                    5 => pub fn sif_init();
                    7 => pub fn sif_set_dma(list: *mut SifDmaTransfer, count: i32) -> u32;
                    8 => pub fn sif_dma_stat(id: u32) -> i32;
                    29 => pub fn sif_check_init() -> i32;
                ]
            );
        }
    };
}

/// Imports resident `sifcmd` command & RPC server registration routines.
#[macro_export]
macro_rules! use_sifcmd {
    () => {
        pub mod sifcmd {
            use core::ffi::c_void;
            use $crate::kernel::SifRpcCallback;
            $crate::iop_import_lib!(
                lib = "sifcmd",
                version = 0x0101,
                ascii8 = "sifcmd\\0\\0",
                fns = [
                    12 => pub fn sif_send_cmd(cmd: u32, packet: *mut c_void, pkt_len: i32, src: *mut c_void, dst: *mut c_void, size: i32) -> u32;
                    14 => pub fn sif_init_rpc(mode: i32);
                    17 => pub fn sif_register_rpc(
                        srv: *mut c_void,
                        sid: u32,
                        func: SifRpcCallback,
                        buf: *mut c_void,
                        cfunc: *mut c_void,
                        cbuf: *mut c_void,
                        queue: *mut c_void,
                    );
                    19 => pub fn sif_set_rpc_queue(queue: *mut c_void, thread_id: i32);
                    22 => pub fn sif_rpc_loop(queue: *mut c_void) -> !;
                    24 => pub fn sif_remove_rpc(srv: *mut c_void, queue: *mut c_void) -> *mut c_void;
                    25 => pub fn sif_remove_rpc_queue(queue: *mut c_void) -> *mut c_void;
                ]
            );
        }
    };
}

/// Imports resident `stdio` formatted TTY logging (`printf`).
#[macro_export]
macro_rules! use_stdio {
    () => {
        pub mod stdio {
            $crate::iop_import_lib!(
                lib = "stdio",
                version = 0x0102,
                ascii8 = "stdio\\0\\0\\0",
                fns = [
                    4 => pub fn iop_printf(fmt: *const u8, ...) -> i32;
                ]
            );
        }
    };
}

/// Callback signature invoked by RustedPS2's native `rps2dev9` IRQ 13 multiplexer.
pub type Dev9IrqCallback = extern "C" fn(active_bits: u16) -> i32;

/// Imports RustedPS2's native resident `rps2dev9` (v1.00) SPEED expansion bay library.
#[macro_export]
macro_rules! use_rps2_dev9 {
    () => {
        pub mod rps2dev9 {
            use $crate::kernel::Dev9IrqCallback;
            $crate::iop_import_lib!(
                lib = "rps2dev9",
                version = 0x0100,
                ascii8 = "rps2dev9",
                fns = [
                    4 => pub fn get_hw_rev() -> u16;
                    5 => pub fn get_caps() -> u16;
                    6 => pub fn register_irq(mask: u16, cb: Dev9IrqCallback) -> i32;
                    7 => pub fn enable_irq_mask(mask: u16);
                    8 => pub fn disable_irq_mask(mask: u16);
                    9 => pub fn read_eeprom(word_addr: u8) -> u16;
                    10 => pub fn read_mac(out6: *mut u8) -> i32;
                    11 => pub fn unregister_irq(slot: i32) -> i32;
                ]
            );
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::size_of;

    #[test]
    fn kernel_param_sizes_match_abi() {
        #[cfg(target_pointer_width = "32")]
        {
            assert_eq!(size_of::<IopThreadParam>(), 20);
            assert_eq!(size_of::<SifDmaTransfer>(), 16);
        }
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(size_of::<IopThreadParam>(), 24);
            assert_eq!(size_of::<SifDmaTransfer>(), 24);
        }
        assert_eq!(size_of::<IopSemaParam>(), 16);
        assert_eq!(size_of::<IopSysClock>(), 8);
        assert!(size_of::<SifRpcServerSlot>() >= 68);
        assert!(size_of::<SifRpcQueueSlot>() >= 24);
    }
}
