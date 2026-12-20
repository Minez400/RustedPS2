//! Safe `#![no_std]` wrappers for EE kernel threads and 16-byte-aligned stacks.
//! Synchronization primitives (`Semaphore`, `Ps2Mutex`) live in [`crate::sync`] and are re-exported here.

#[cfg(target_arch = "mips")]
use crate::syscall_thread::{
    change_thread_priority, create_thread, delete_thread, get_thread_id, refer_thread_status,
    rotate_thread_ready_queue, sleep_thread, start_thread, suspend_thread, terminate_thread,
    wake_thread_from_isr, wakeup_thread, EeThreadAttr, EeThreadStatus,
};
#[cfg(not(target_arch = "mips"))]
use crate::syscall_thread::{EeThreadAttr, EeThreadStatus};

pub use crate::sync::{Ps2Mutex, Ps2MutexGuard, Semaphore};

/// Minimum recommended EE thread stack size in bytes.
pub const MIN_THREAD_STACK_BYTES: usize = 1024;
/// Default EE user thread priority (1 = highest user, 127 = lowest).
pub const DEFAULT_THREAD_PRIORITY: i32 = 64;

/// Statically or arena-allocatable 16-byte aligned stack buffer for EE threads (`#![no_std]`).
#[repr(C, align(16))]
pub struct ThreadStack<const N: usize> {
    bytes: [u8; N],
}

impl<const N: usize> ThreadStack<N> {
    #[inline]
    pub const fn new() -> Self {
        Self { bytes: [0; N] }
    }

    #[inline]
    pub const fn len(&self) -> usize {
        N
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        N == 0
    }

    #[inline]
    pub fn as_mut_ptr(&mut self) -> *mut u8 {
        self.bytes.as_mut_ptr()
    }
}

impl<const N: usize> Default for ThreadStack<N> {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadError {
    StackTooSmall,
    UnalignedStack,
    InvalidPriority,
    CreateFailed(i32),
    StartFailed(i32),
    SyscallFailed(i32),
    UnsupportedOnHost,
}

/// Unique handle to a created/started EE Kernel thread (not `Copy` so `terminate_and_delete` consumes it).
#[derive(Debug, PartialEq, Eq)]
pub struct ThreadHandle {
    id: i32,
}

impl ThreadHandle {
    /// Spawns and starts a new EE kernel thread using caller-owned 16-byte-aligned `stack`.
    ///
    /// # Safety
    /// `entry` must not return normally without terminating cleanly, or should exit via
    /// [`crate::syscall_thread::exit_delete_thread`]. `arg` pointer (if dereferenced) must remain valid for the
    /// lifetime of the thread.
    pub unsafe fn spawn<const N: usize>(
        entry: extern "C" fn(*mut core::ffi::c_void),
        arg: *mut core::ffi::c_void,
        stack: &'static mut ThreadStack<N>,
        priority: i32,
    ) -> Result<Self, ThreadError> {
        if stack.len() < MIN_THREAD_STACK_BYTES {
            return Err(ThreadError::StackTooSmall);
        }
        let stack_addr = stack.as_mut_ptr() as usize;
        if !stack_addr.is_multiple_of(16) || !stack.len().is_multiple_of(16) {
            return Err(ThreadError::UnalignedStack);
        }
        if !(1..=127).contains(&priority) {
            return Err(ThreadError::InvalidPriority);
        }

        #[cfg(target_arch = "mips")]
        {
            let gp: u32;
            unsafe {
                core::arch::asm!("move {0}, $gp", out(reg) gp, options(nomem, nostack));
            }
            let mut attr = EeThreadAttr {
                status: 0,
                func: entry as usize as u32,
                stack: stack_addr as u32,
                stack_size: stack.len() as i32,
                gp_reg: gp,
                initial_priority: priority,
                current_priority: priority,
                attr: 0,
                option: 0,
            };
            let tid = unsafe { create_thread(&mut attr) };
            if tid < 0 {
                return Err(ThreadError::CreateFailed(tid));
            }
            let rc = unsafe { start_thread(tid, arg as usize as u32) };
            if rc < 0 {
                let _ = delete_thread(tid);
                return Err(ThreadError::StartFailed(rc));
            }
            Ok(Self { id: tid })
        }

        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (entry, arg, EeThreadAttr::default());
            Err(ThreadError::UnsupportedOnHost)
        }
    }

    #[inline]
    pub const fn id(&self) -> i32 {
        self.id
    }

    pub fn wakeup(&self) -> Result<(), ThreadError> {
        #[cfg(target_arch = "mips")]
        {
            let rc = wakeup_thread(self.id);
            if rc < 0 {
                return Err(ThreadError::SyscallFailed(rc));
            }
            Ok(())
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Err(ThreadError::UnsupportedOnHost)
        }
    }

    /// Wakes the thread from inside an EE interrupt/DMAC handler (`iWakeupThread`, syscall `-0x34`).
    ///
    /// # Safety
    /// Must only be called from an EE interrupt or DMAC handler context.
    pub unsafe fn iwakeup(&self) -> Result<(), ThreadError> {
        #[cfg(target_arch = "mips")]
        {
            let rc = unsafe { wake_thread_from_isr(self.id) };
            if rc < 0 {
                return Err(ThreadError::SyscallFailed(rc));
            }
            Ok(())
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Err(ThreadError::UnsupportedOnHost)
        }
    }

    pub fn suspend(&self) -> Result<(), ThreadError> {
        #[cfg(target_arch = "mips")]
        {
            let rc = suspend_thread(self.id);
            if rc < 0 {
                return Err(ThreadError::SyscallFailed(rc));
            }
            Ok(())
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Err(ThreadError::UnsupportedOnHost)
        }
    }

    pub fn resume(&self) -> Result<(), ThreadError> {
        #[cfg(target_arch = "mips")]
        {
            let rc = crate::syscall_thread::resume_thread(self.id);
            if rc < 0 {
                return Err(ThreadError::SyscallFailed(rc));
            }
            Ok(())
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Err(ThreadError::UnsupportedOnHost)
        }
    }

    pub fn change_priority(&self, priority: i32) -> Result<(), ThreadError> {
        if !(1..=127).contains(&priority) {
            return Err(ThreadError::InvalidPriority);
        }
        #[cfg(target_arch = "mips")]
        {
            let rc = change_thread_priority(self.id, priority);
            if rc < 0 {
                return Err(ThreadError::SyscallFailed(rc));
            }
            Ok(())
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Err(ThreadError::UnsupportedOnHost)
        }
    }

    pub fn terminate_and_delete(self) -> Result<(), ThreadError> {
        #[cfg(target_arch = "mips")]
        {
            let _ = terminate_thread(self.id);
            let rc = delete_thread(self.id);
            if rc < 0 {
                return Err(ThreadError::SyscallFailed(rc));
            }
            Ok(())
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Err(ThreadError::UnsupportedOnHost)
        }
    }

    pub fn status(&self) -> Option<EeThreadStatus> {
        #[cfg(target_arch = "mips")]
        {
            let mut st = EeThreadStatus::default();
            let rc = refer_thread_status(self.id, &mut st);
            if rc >= 0 {
                Some(st)
            } else {
                None
            }
        }
        #[cfg(not(target_arch = "mips"))]
        {
            None
        }
    }
}

/// Returns the running EE thread ID (`0` on host).
#[inline]
pub fn current_thread_id() -> i32 {
    #[cfg(target_arch = "mips")]
    {
        get_thread_id()
    }
    #[cfg(not(target_arch = "mips"))]
    {
        0
    }
}

/// Yields execution to other ready threads at `priority` via `RotateThreadReadyQueue`.
#[inline]
pub fn yield_ready_queue(priority: i32) {
    #[cfg(target_arch = "mips")]
    {
        let _ = rotate_thread_ready_queue(priority);
    }
    #[cfg(not(target_arch = "mips"))]
    let _ = priority;
}

/// Puts the calling EE thread to sleep until woken via [`ThreadHandle::wakeup`].
#[inline]
pub fn sleep_current_thread() {
    #[cfg(target_arch = "mips")]
    {
        let _ = sleep_thread();
    }
}
