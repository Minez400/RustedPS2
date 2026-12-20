//! `#![no_std]` EE Kernel synchronization primitives (`Semaphore`, `Ps2Mutex`, `Ps2MutexGuard`).

use core::cell::UnsafeCell;
use core::marker::PhantomData;
use core::ops::{Deref, DerefMut};

use crate::syscall::EeSemaAttr;
#[cfg(target_arch = "mips")]
use crate::syscall::{create_sema, delete_sema, isignal_sema, signal_sema, wait_sema};
#[cfg(target_arch = "mips")]
use crate::syscall_thread::poll_sema;
use crate::thread::ThreadError;

/// EE Kernel counting semaphore (backed by `CreateSema`/`WaitSema` on PS2 and an atomic counter on host).
pub struct Semaphore {
    #[cfg(target_arch = "mips")]
    id: i32,
    #[cfg(not(target_arch = "mips"))]
    host_count: core::sync::atomic::AtomicI32,
    #[cfg(not(target_arch = "mips"))]
    max_count: i32,
}

impl Semaphore {
    pub fn new(init_count: i32, max_count: i32) -> Result<Self, ThreadError> {
        #[cfg(target_arch = "mips")]
        {
            let mut attr = EeSemaAttr {
                max_count,
                init_count,
                ..EeSemaAttr::default()
            };
            let id = create_sema(&mut attr);
            if id < 0 {
                return Err(ThreadError::CreateFailed(id));
            }
            Ok(Self { id })
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = EeSemaAttr::default();
            Ok(Self {
                host_count: core::sync::atomic::AtomicI32::new(init_count),
                max_count: max_count.max(1),
            })
        }
    }

    #[inline]
    pub fn wait(&self) -> bool {
        #[cfg(target_arch = "mips")]
        {
            wait_sema(self.id) >= 0
        }
        #[cfg(not(target_arch = "mips"))]
        {
            use core::sync::atomic::Ordering;
            loop {
                let cur = self.host_count.load(Ordering::Acquire);
                if cur > 0 {
                    if self
                        .host_count
                        .compare_exchange(cur, cur - 1, Ordering::AcqRel, Ordering::Relaxed)
                        .is_ok()
                    {
                        return true;
                    }
                } else {
                    core::hint::spin_loop();
                }
            }
        }
    }

    #[inline]
    pub fn poll(&self) -> bool {
        #[cfg(target_arch = "mips")]
        {
            poll_sema(self.id) >= 0
        }
        #[cfg(not(target_arch = "mips"))]
        {
            use core::sync::atomic::Ordering;
            let cur = self.host_count.load(Ordering::Acquire);
            if cur > 0 {
                self.host_count
                    .compare_exchange(cur, cur - 1, Ordering::AcqRel, Ordering::Relaxed)
                    .is_ok()
            } else {
                false
            }
        }
    }

    #[inline]
    pub fn signal(&self) -> bool {
        #[cfg(target_arch = "mips")]
        {
            signal_sema(self.id) >= 0
        }
        #[cfg(not(target_arch = "mips"))]
        {
            use core::sync::atomic::Ordering;
            loop {
                let cur = self.host_count.load(Ordering::Acquire);
                if cur >= self.max_count {
                    return false;
                }
                if self
                    .host_count
                    .compare_exchange(cur, cur + 1, Ordering::AcqRel, Ordering::Relaxed)
                    .is_ok()
                {
                    return true;
                }
            }
        }
    }

    /// Signals from inside an interrupt/DMAC handler (`iSignalSema`, syscall `-0x43`).
    ///
    /// # Safety
    /// Must only be invoked from an EE interrupt or DMAC handler context (not normal thread context).
    #[inline]
    pub unsafe fn isignal(&self) -> bool {
        #[cfg(target_arch = "mips")]
        {
            unsafe { isignal_sema(self.id) >= 0 }
        }
        #[cfg(not(target_arch = "mips"))]
        {
            self.signal()
        }
    }

    #[inline]
    pub fn raw_id(&self) -> i32 {
        #[cfg(target_arch = "mips")]
        {
            self.id
        }
        #[cfg(not(target_arch = "mips"))]
        {
            0
        }
    }
}

impl Drop for Semaphore {
    fn drop(&mut self) {
        #[cfg(target_arch = "mips")]
        {
            let _ = delete_sema(self.id);
        }
    }
}

#[cfg(target_arch = "mips")]
struct SemaHandle(core::cell::Cell<i32>);

#[cfg(target_arch = "mips")]
impl Drop for SemaHandle {
    fn drop(&mut self) {
        let id = self.0.get();
        if id >= 0 {
            let _ = delete_sema(id);
        }
    }
}

/// Mutual exclusion lock backed on PS2 by an EE Kernel semaphore (non-spinning wait) and
/// on host builds by a lock-free atomic flag (`#![no_std]`).
pub struct Ps2Mutex<T> {
    #[cfg(target_arch = "mips")]
    sema_id: SemaHandle,
    #[cfg(not(target_arch = "mips"))]
    locked: core::sync::atomic::AtomicBool,
    value: UnsafeCell<T>,
}

unsafe impl<T: Send> Send for Ps2Mutex<T> {}
unsafe impl<T: Send> Sync for Ps2Mutex<T> {}

impl<T> Ps2Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self {
            #[cfg(target_arch = "mips")]
            sema_id: SemaHandle(core::cell::Cell::new(-1)),
            #[cfg(not(target_arch = "mips"))]
            locked: core::sync::atomic::AtomicBool::new(false),
            value: UnsafeCell::new(value),
        }
    }

    #[cfg(target_arch = "mips")]
    fn ensure_sema(&self) -> i32 {
        crate::critical::without_interrupts(|| {
            let id = self.sema_id.0.get();
            if id >= 0 {
                return id;
            }
            let mut attr = EeSemaAttr {
                max_count: 1,
                init_count: 1,
                ..EeSemaAttr::default()
            };
            let created = create_sema(&mut attr);
            self.sema_id.0.set(created);
            created
        })
    }

    pub fn lock(&self) -> Ps2MutexGuard<'_, T> {
        #[cfg(target_arch = "mips")]
        {
            let id = self.ensure_sema();
            assert!(id >= 0, "Ps2Mutex::lock failed to create EE kernel semaphore");
            let res = wait_sema(id);
            assert!(res >= 0, "Ps2Mutex::lock WaitSema failed");
        }
        #[cfg(not(target_arch = "mips"))]
        {
            use core::sync::atomic::Ordering;
            while self
                .locked
                .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_err()
            {
                core::hint::spin_loop();
            }
        }
        Ps2MutexGuard {
            mutex: self,
            _not_send: PhantomData,
        }
    }

    pub fn try_lock(&self) -> Option<Ps2MutexGuard<'_, T>> {
        #[cfg(target_arch = "mips")]
        {
            let id = self.ensure_sema();
            if id >= 0 && poll_sema(id) >= 0 {
                Some(Ps2MutexGuard {
                    mutex: self,
                    _not_send: PhantomData,
                })
            } else {
                None
            }
        }
        #[cfg(not(target_arch = "mips"))]
        {
            use core::sync::atomic::Ordering;
            if self
                .locked
                .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_ok()
            {
                Some(Ps2MutexGuard {
                    mutex: self,
                    _not_send: PhantomData,
                })
            } else {
                None
            }
        }
    }

    #[inline]
    pub fn into_inner(self) -> T {
        self.value.into_inner()
    }
}

pub struct Ps2MutexGuard<'a, T> {
    mutex: &'a Ps2Mutex<T>,
    _not_send: PhantomData<*const ()>,
}

// Safety: Sharing `&Ps2MutexGuard<T>` across threads only exposes `&T`, so it is sound iff `T: Sync`.
unsafe impl<T: Sync> Sync for Ps2MutexGuard<'_, T> {}

impl<T> Deref for Ps2MutexGuard<'_, T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        unsafe { &*self.mutex.value.get() }
    }
}

impl<T> DerefMut for Ps2MutexGuard<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.mutex.value.get() }
    }
}

impl<T> Drop for Ps2MutexGuard<'_, T> {
    fn drop(&mut self) {
        #[cfg(target_arch = "mips")]
        {
            let id = self.mutex.sema_id.0.get();
            if id >= 0 {
                let _ = signal_sema(id);
            }
        }
        #[cfg(not(target_arch = "mips"))]
        {
            self.mutex
                .locked
                .store(false, core::sync::atomic::Ordering::Release);
        }
    }
}
