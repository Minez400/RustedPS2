//! Single-core EE critical sections and `#![no_std]` synchronization cells
//! preserving prior `COP0 Status.EIE` interrupt state on MIPS R5900 and using
//! lock-free atomics on multi-threaded host builds.

use core::cell::UnsafeCell;
use core::marker::PhantomData;
use core::mem::MaybeUninit;
use core::ops::{Deref, DerefMut};
#[cfg(not(target_arch = "mips"))]
use core::sync::atomic::{AtomicBool, Ordering};

/// Executes `f` with EE interrupts disabled (`DI; SYNC.P` ... restoring prior `EI` state) on MIPS R5900.
/// Nestable safely when already called with interrupts disabled.
#[inline]
pub fn without_interrupts<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(target_arch = "mips")]
    let was_enabled = crate::syscall::disable_interrupts();

    let result = f();

    #[cfg(target_arch = "mips")]
    if was_enabled {
        let _ = crate::syscall::enable_interrupts();
    }

    result
}

/// Disables EE interrupts and halts the current thread safely forever (R5900 `nop`-padded spin).
#[inline(never)]
pub fn halt_forever() -> ! {
    #[cfg(target_arch = "mips")]
    let _ = crate::syscall::disable_interrupts();
    loop {
        #[cfg(target_arch = "mips")]
        crate::syscall::spin_nops();
        #[cfg(not(target_arch = "mips"))]
        core::hint::spin_loop();
    }
}

/// Interrupt-safe short critical-section cell (`DI/EI` on MIPS R5900, atomic spinlock on host).
///
/// Ideal for small state, flags, counters, and DMA staging buffers accessed briefly without
/// re-entrancy or ISR races.
pub struct CriticalCell<T> {
    #[cfg(not(target_arch = "mips"))]
    lock: AtomicBool,
    value: UnsafeCell<T>,
}

// Safety: Mutual exclusion is enforced via `DI/EI` on single-core EE MIPS and an atomic spinlock on host.
unsafe impl<T: Send> Sync for CriticalCell<T> {}
unsafe impl<T: Send> Send for CriticalCell<T> {}

impl<T> CriticalCell<T> {
    #[inline]
    pub const fn new(value: T) -> Self {
        Self {
            #[cfg(not(target_arch = "mips"))]
            lock: AtomicBool::new(false),
            value: UnsafeCell::new(value),
        }
    }

    /// Runs `f` with exclusive `&mut T` access inside a critical section.
    #[inline]
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        #[cfg(target_arch = "mips")]
        {
            without_interrupts(|| {
                // Safety: Interrupts are disabled on single-core EE and no nested call to `self.with`
                // can overlap with interrupts masked (caller must not re-enter the same cell).
                let v = unsafe { &mut *self.value.get() };
                f(v)
            })
        }
        #[cfg(not(target_arch = "mips"))]
        {
            while self
                .lock
                .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_err()
            {
                core::hint::spin_loop();
            }
            struct Unlock<'a>(&'a AtomicBool);
            impl Drop for Unlock<'_> {
                fn drop(&mut self) {
                    self.0.store(false, Ordering::Release);
                }
            }
            let _guard = Unlock(&self.lock);
            // Safety: Exclusive ownership is held by `self.lock` until `_guard` drops.
            let v = unsafe { &mut *self.value.get() };
            f(v)
        }
    }

    #[inline]
    pub fn get(&self) -> T
    where
        T: Copy,
    {
        self.with(|v| *v)
    }

    #[inline]
    pub fn set(&self, value: T) {
        self.with(|v| *v = value);
    }

    #[inline]
    pub fn replace(&self, value: T) -> T {
        self.with(|v| core::mem::replace(v, value))
    }
}

/// Non-reentrant exclusive borrow cell with interrupts kept enabled during the borrow.
///
/// Uses `DI/EI` on MIPS R5900 (and `AtomicBool` CAS on host) solely to acquire/release the
/// busy bit, guaranteeing sound single-owner `&mut T` access without blocking IRQs during long work.
pub struct CriticalBorrowCell<T> {
    #[cfg(target_arch = "mips")]
    busy: UnsafeCell<bool>,
    #[cfg(not(target_arch = "mips"))]
    busy: AtomicBool,
    value: UnsafeCell<T>,
}

// Safety: Only one `CriticalBorrowGuard` can exist at a time, enforced by `DI/EI` on MIPS and atomic CAS on host.
unsafe impl<T: Send> Sync for CriticalBorrowCell<T> {}
unsafe impl<T: Send> Send for CriticalBorrowCell<T> {}

/// RAII exclusive borrow guard returned by [`CriticalBorrowCell`].
pub struct CriticalBorrowGuard<'a, T> {
    cell: &'a CriticalBorrowCell<T>,
    _not_send: PhantomData<*const ()>,
}

// Safety: Sharing `&CriticalBorrowGuard<T>` across threads only exposes `&T`, which is safe iff `T: Sync`.
unsafe impl<T: Sync> Sync for CriticalBorrowGuard<'_, T> {}

impl<T> Deref for CriticalBorrowGuard<'_, T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        // Safety: Exclusive borrow is held while this guard is alive.
        unsafe { &*self.cell.value.get() }
    }
}

impl<T> DerefMut for CriticalBorrowGuard<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        // Safety: Exclusive borrow is held while this guard is alive.
        unsafe { &mut *self.cell.value.get() }
    }
}

impl<T> Drop for CriticalBorrowGuard<'_, T> {
    #[inline]
    fn drop(&mut self) {
        self.cell.release_busy();
    }
}

impl<T> CriticalBorrowCell<T> {
    #[inline]
    pub const fn new(value: T) -> Self {
        Self {
            #[cfg(target_arch = "mips")]
            busy: UnsafeCell::new(false),
            #[cfg(not(target_arch = "mips"))]
            busy: AtomicBool::new(false),
            value: UnsafeCell::new(value),
        }
    }

    #[inline]
    fn try_acquire_busy(&self) -> bool {
        #[cfg(target_arch = "mips")]
        {
            without_interrupts(|| unsafe {
                let slot = self.busy.get();
                if *slot {
                    false
                } else {
                    *slot = true;
                    true
                }
            })
        }
        #[cfg(not(target_arch = "mips"))]
        {
            self.busy
                .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_ok()
        }
    }

    #[inline]
    fn release_busy(&self) {
        #[cfg(target_arch = "mips")]
        {
            without_interrupts(|| unsafe {
                *self.busy.get() = false;
            });
        }
        #[cfg(not(target_arch = "mips"))]
        {
            self.busy.store(false, Ordering::Release);
        }
    }

    /// Attempts to borrow `&mut T`, returning `None` if already borrowed (never panics).
    #[inline]
    pub fn try_borrow_mut(&self) -> Option<CriticalBorrowGuard<'_, T>> {
        if self.try_acquire_busy() {
            Some(CriticalBorrowGuard {
                cell: self,
                _not_send: PhantomData,
            })
        } else {
            None
        }
    }

    /// Borrows `&mut T`, panicking if a re-entrant or concurrent borrow is already active.
    #[inline]
    pub fn borrow_mut(&self) -> CriticalBorrowGuard<'_, T> {
        self.try_borrow_mut()
            .expect("re-entrant or concurrent CriticalBorrowCell borrow detected")
    }

    /// Runs `f` with exclusive `&mut T` access, returning `None` if already borrowed.
    #[inline]
    pub fn try_with<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let mut guard = self.try_borrow_mut()?;
        Some(f(&mut guard))
    }

    /// Runs `f` with exclusive `&mut T` access, panicking on re-entrancy.
    #[inline]
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let mut guard = self.borrow_mut();
        f(&mut guard)
    }

    /// Runs `f` with exclusive `&mut T` access, spinning on host threads until available
    /// (on single-core MIPS behaves identically to [`Self::with`]). Safe for shared host test stores.
    #[inline]
    pub fn with_lock<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        #[cfg(target_arch = "mips")]
        {
            self.with(f)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            loop {
                if let Some(mut guard) = self.try_borrow_mut() {
                    return f(&mut guard);
                }
                core::hint::spin_loop();
            }
        }
    }
}

/// Safe one-shot static `.bss` storage cell (`take()` succeeds at most once).
///
/// Keeps large application state off the 256 KB EE thread stack without `unsafe` in user code.
pub struct OnceStatic<T> {
    taken: CriticalCell<bool>,
    value: UnsafeCell<T>,
}

// Safety: `take()` transitions `taken` from `false` to `true` atomically at most once, handing out
// a single `&'static mut T` with no further access possible.
unsafe impl<T: Send> Sync for OnceStatic<T> {}
unsafe impl<T: Send> Send for OnceStatic<T> {}

impl<T> OnceStatic<T> {
    #[inline]
    pub const fn new(value: T) -> Self {
        Self {
            taken: CriticalCell::new(false),
            value: UnsafeCell::new(value),
        }
    }

    /// Claims the unique `&'static mut T` reference, returning `None` on subsequent calls.
    #[allow(clippy::mut_from_ref)]
    #[inline]
    pub fn take(&'static self) -> Option<&'static mut T> {
        let claimed = self.taken.with(|t| {
            if *t {
                false
            } else {
                *t = true;
                true
            }
        });
        if claimed {
            // Safety: `claimed == true` can happen at most once for the lifetime of the program.
            Some(unsafe { &mut *self.value.get() })
        } else {
            None
        }
    }
}

/// Placement-initializable non-reentrant static cell for large structs (e.g. `Ps2App` ~125 KB)
/// that must be initialized directly in `.bss` via `&mut MaybeUninit<T>` without staging on stack.
pub struct CriticalPlacementCell<T> {
    inner: CriticalBorrowCell<(bool, MaybeUninit<T>)>,
}

// Safety: Delegates mutual exclusion to `CriticalBorrowCell`.
unsafe impl<T: Send> Sync for CriticalPlacementCell<T> {}
unsafe impl<T: Send> Send for CriticalPlacementCell<T> {}

impl<T> CriticalPlacementCell<T> {
    #[inline]
    pub const fn uninit() -> Self {
        Self {
            inner: CriticalBorrowCell::new((false, MaybeUninit::uninit())),
        }
    }

    /// Drops any prior initialized value and initializes `T` directly in-place inside `.bss`.
    ///
    /// The `init` closure must initialize the provided `MaybeUninit<T>` slot and return the
    /// resulting `&mut T` pointing to that exact slot.
    pub fn init_in_place(&self, init: impl for<'a> FnOnce(&'a mut MaybeUninit<T>) -> &'a mut T) {
        self.inner.with(|(initialized, slot)| {
            if *initialized {
                *initialized = false;
                // Safety: `*initialized` was true, so `slot` holds a valid `T`.
                unsafe { slot.assume_init_drop() };
            }
            let expected = slot.as_ptr();
            let written: *const T = init(slot);
            assert!(
                core::ptr::eq(written, expected),
                "CriticalPlacementCell::init_in_place closure must initialize the provided slot"
            );
            *initialized = true;
        });
    }

    /// Drops the stored value if initialized.
    pub fn clear(&self) {
        self.inner.with(|(initialized, slot)| {
            if *initialized {
                *initialized = false;
                // Safety: `*initialized` was true, so `slot` holds a valid `T`.
                unsafe { slot.assume_init_drop() };
            }
        });
    }

    /// Runs `f` if initialized and not currently borrowed; returns `None` if uninitialized OR busy.
    #[inline]
    pub fn try_with<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        self.inner.try_with(|(initialized, slot)| {
            if !*initialized {
                return None;
            }
            // Safety: `*initialized` is true and exclusive borrow is held.
            Some(f(unsafe { slot.assume_init_mut() }))
        })?
    }

    /// Runs `f` with `&mut T`, panicking if uninitialized or re-entrantly borrowed.
    #[inline]
    pub fn with<R>(&self, uninit_msg: &'static str, f: impl FnOnce(&mut T) -> R) -> R {
        self.inner.with(|(initialized, slot)| {
            if !*initialized {
                panic!("{uninit_msg}");
            }
            // Safety: `*initialized` is true and exclusive borrow is held.
            f(unsafe { slot.assume_init_mut() })
        })
    }
}
