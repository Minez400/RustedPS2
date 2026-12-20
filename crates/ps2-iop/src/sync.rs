//! `#![no_std]` interrupt-safe synchronization primitives for PlayStation 2 IOP drivers.
//!
//! Eliminates duplicated `SyncCell` wrappers and `&mut` aliasing UB across IRQ handlers,
//! SIF RPC threads, and hardware DMA pools.

use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
#[cfg(not(target_arch = "mips"))]
use core::sync::atomic::{AtomicBool, Ordering};

/// Abstraction over IOP interrupt masking provided automatically by `ps2_iop::use_intrman!()`.
pub trait IrqController {
    /// Executes `f` with CPU interrupts masked and restores the prior interrupt state on exit.
    fn with_irq_disabled<R>(f: impl FnOnce() -> R) -> R;
}

/// No-op interrupt controller for state accessed exclusively from a single IOP thread (never an ISR).
pub struct SingleThread;

impl IrqController for SingleThread {
    #[inline]
    fn with_irq_disabled<R>(f: impl FnOnce() -> R) -> R {
        f()
    }
}

/// Interrupt-safe critical-section cell for IOP driver state shared between threads and ISRs.
///
/// Uses `intrman::cpu_suspend_intr` / `cpu_resume_intr` (via `C: IrqController`) on MIPS R3000A,
/// and an atomic spinlock on multi-threaded host builds.
pub struct IrqCell<T> {
    #[cfg(not(target_arch = "mips"))]
    lock: AtomicBool,
    value: UnsafeCell<T>,
}

// Safety: Mutual exclusion is enforced via interrupt masking on single-core IOP and atomic spinlock on host.
unsafe impl<T: Send> Sync for IrqCell<T> {}
unsafe impl<T: Send> Send for IrqCell<T> {}

impl<T> IrqCell<T> {
    #[inline]
    pub const fn new(value: T) -> Self {
        Self {
            #[cfg(not(target_arch = "mips"))]
            lock: AtomicBool::new(false),
            value: UnsafeCell::new(value),
        }
    }

    /// Runs `f` with exclusive `&mut T` access while interrupts are suspended via `C`.
    #[inline]
    pub fn with<C: IrqController, R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        #[cfg(target_arch = "mips")]
        {
            C::with_irq_disabled(|| {
                // Safety: Single-core IOP R3000A with interrupts suspended; caller must not re-enter.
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
            C::with_irq_disabled(|| {
                // Safety: Exclusive lock is held until `_guard` drops.
                let v = unsafe { &mut *self.value.get() };
                f(v)
            })
        }
    }

    /// Reads a `Copy` value atomically with respect to interrupts.
    #[inline]
    pub fn get<C: IrqController>(&self) -> T
    where
        T: Copy,
    {
        self.with::<C, _>(|v| *v)
    }

    /// Writes a value atomically with respect to interrupts.
    #[inline]
    pub fn set<C: IrqController>(&self, value: T) {
        self.with::<C, _>(|v| *v = value);
    }

    /// Returns the raw pointer to the inner storage (for DMA/RPC kernel registration only).
    #[inline]
    pub fn as_ptr(&self) -> *mut T {
        self.value.get()
    }
}

/// Non-reentrant exclusive borrow cell keeping IOP interrupts **enabled** during the borrow.
///
/// Only the busy flag transition runs under `C::with_irq_disabled`, preventing long DMA/RPC
/// operations or callback dispatches from masking hardware IRQs while still forbidding aliasing `&mut`.
pub struct IopBorrowCell<T> {
    #[cfg(target_arch = "mips")]
    busy: UnsafeCell<bool>,
    #[cfg(not(target_arch = "mips"))]
    busy: AtomicBool,
    value: UnsafeCell<T>,
}

// Safety: Only one `IopBorrowGuard` may exist at a time.
unsafe impl<T: Send> Sync for IopBorrowCell<T> {}
unsafe impl<T: Send> Send for IopBorrowCell<T> {}

/// RAII exclusive borrow guard returned by [`IopBorrowCell`].
pub struct IopBorrowGuard<'a, T, C: IrqController> {
    cell: &'a IopBorrowCell<T>,
    _ctrl: core::marker::PhantomData<C>,
}

impl<T, C: IrqController> Deref for IopBorrowGuard<'_, T, C> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        // Safety: Exclusive borrow is held while this guard is alive.
        unsafe { &*self.cell.value.get() }
    }
}

impl<T, C: IrqController> DerefMut for IopBorrowGuard<'_, T, C> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        // Safety: Exclusive borrow is held while this guard is alive.
        unsafe { &mut *self.cell.value.get() }
    }
}

impl<T, C: IrqController> Drop for IopBorrowGuard<'_, T, C> {
    #[inline]
    fn drop(&mut self) {
        self.cell.release::<C>();
    }
}

impl<T> IopBorrowCell<T> {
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

    #[allow(clippy::extra_unused_type_parameters)]
    #[inline]
    fn try_acquire<C: IrqController>(&self) -> bool {
        #[cfg(target_arch = "mips")]
        {
            C::with_irq_disabled(|| unsafe {
                let p = self.busy.get();
                if *p {
                    false
                } else {
                    *p = true;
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

    #[allow(clippy::extra_unused_type_parameters)]
    #[inline]
    fn release<C: IrqController>(&self) {
        #[cfg(target_arch = "mips")]
        {
            C::with_irq_disabled(|| unsafe {
                *self.busy.get() = false;
            });
        }
        #[cfg(not(target_arch = "mips"))]
        {
            self.busy.store(false, Ordering::Release);
        }
    }

    /// Attempts to borrow `&mut T` exclusively without blocking IRQs; returns `None` if already borrowed.
    #[inline]
    pub fn try_borrow_mut<C: IrqController>(&self) -> Option<IopBorrowGuard<'_, T, C>> {
        if self.try_acquire::<C>() {
            Some(IopBorrowGuard {
                cell: self,
                _ctrl: core::marker::PhantomData,
            })
        } else {
            None
        }
    }

    /// Runs `f` with exclusive `&mut T`, returning `None` if already borrowed.
    #[inline]
    pub fn try_with<C: IrqController, R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let mut g = self.try_borrow_mut::<C>()?;
        Some(f(&mut g))
    }

    /// Returns the raw pointer to the inner storage (for DMA/RPC kernel registration only).
    #[inline]
    pub fn as_ptr(&self) -> *mut T {
        self.value.get()
    }
}

/// Hardware/kernel-owned static `.bss` storage (e.g., SIF RPC descriptors, DMA rings, OHCI HCCA).
///
/// Exposes only raw pointers so drivers never hold long-lived `&mut` references across
/// kernel loops (`sif_rpc_loop`) or concurrent DMA transfers.
pub struct DmaStatic<T>(UnsafeCell<T>);

// Safety: Access is mediated through raw pointers and hardware/kernel ownership protocols.
unsafe impl<T: Send> Sync for DmaStatic<T> {}
unsafe impl<T: Send> Send for DmaStatic<T> {}

impl<T> DmaStatic<T> {
    #[inline]
    pub const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    #[inline]
    pub fn as_ptr(&self) -> *mut T {
        self.0.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn irq_cell_and_borrow_cell_enforce_exclusive_access() {
        let cell = IrqCell::new(41u32);
        cell.with::<SingleThread, _>(|v| *v += 1);
        assert_eq!(cell.get::<SingleThread>(), 42);

        let b = IopBorrowCell::new(10u32);
        let mut g = b.try_borrow_mut::<SingleThread>().expect("first borrow");
        assert!(b.try_borrow_mut::<SingleThread>().is_none());
        *g = 20;
        drop(g);
        assert_eq!(b.try_with::<SingleThread, _>(|v| *v), Some(20));
    }
}
