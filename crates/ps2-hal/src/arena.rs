//! Deterministic 16-byte aligned bump arena for PS2 Frame, Level, and Scratchpad memory.

use ps2_formats::Qword;

/// Zero-fragmentation bump allocator backed by 16-byte aligned `Qword` storage.
/// Powers `FrameArena` (reset per VBlank), `LevelArena` (reset per scene), and `ScratchpadArena`.
pub struct BumpArena<'a> {
    storage: &'a mut [Qword],
    cursor: usize,
}

impl<'a> BumpArena<'a> {
    #[inline]
    pub fn from_qwords(storage: &'a mut [Qword]) -> Self {
        Self { storage, cursor: 0 }
    }

    /// Allocates `count` contiguous 16-byte aligned quadwords, returning `None` if exhausted.
    pub fn alloc_qwords(&mut self, count: usize) -> Option<&mut [Qword]> {
        let end = self.cursor.checked_add(count)?;
        if end > self.storage.len() {
            return None;
        }
        let start = self.cursor;
        self.cursor = end;
        Some(&mut self.storage[start..end])
    }

    /// Allocates two contiguous, disjoint 16-byte aligned quadword slices simultaneously,
    /// advancing the arena cursor permanently (returning `None` without moving the cursor if full).
    pub fn alloc_pair(
        &mut self,
        first_count: usize,
        second_count: usize,
    ) -> Option<(&mut [Qword], &mut [Qword])> {
        let total = first_count.checked_add(second_count)?;
        let end = self.cursor.checked_add(total)?;
        if end > self.storage.len() {
            return None;
        }
        let start = self.cursor;
        self.cursor = end;
        Some(self.storage[start..end].split_at_mut(first_count))
    }

    #[inline]
    pub fn reset(&mut self) {
        self.cursor = 0;
    }

    #[inline]
    pub fn capacity_bytes(&self) -> usize {
        self.storage.len() * 16
    }

    #[inline]
    pub fn used_bytes(&self) -> usize {
        self.cursor * 16
    }

    #[inline]
    pub fn remaining_bytes(&self) -> usize {
        (self.storage.len() - self.cursor) * 16
    }

    /// Creates a scoped sub-allocator over the remaining free region that can hand out multiple
    /// simultaneous disjoint `&'b mut [Qword]` slices with zero `unsafe` (borrowing `&mut self`
    /// prevents `reset()` while any subslice is live).
    #[inline]
    pub fn scope<'b>(&'b mut self) -> BumpScope<'b> {
        BumpScope {
            rest: &mut self.storage[self.cursor..],
        }
    }

    /// Consumes the arena into a [`BumpScope`] with the full backing lifetime `'a`, allowing
    /// unlimited simultaneous disjoint `&'a mut [Qword]` slices with zero `unsafe`.
    #[inline]
    pub fn into_scope(self) -> BumpScope<'a> {
        BumpScope {
            rest: &mut self.storage[self.cursor..],
        }
    }
}

/// Scoped bump sub-allocator permitting multiple simultaneous disjoint mutable allocations.
pub struct BumpScope<'a> {
    rest: &'a mut [Qword],
}

impl<'a> BumpScope<'a> {
    /// Splits off `count` contiguous 16-byte aligned quadwords with lifetime `'a`, allowing
    /// multiple live mutable slices simultaneously without `unsafe`.
    pub fn alloc_qwords(&mut self, count: usize) -> Option<&'a mut [Qword]> {
        if count > self.rest.len() {
            return None;
        }
        let slice = core::mem::take(&mut self.rest);
        let (head, tail) = slice.split_at_mut(count);
        self.rest = tail;
        Some(head)
    }

    #[inline]
    pub fn remaining_bytes(&self) -> usize {
        self.rest.len() * 16
    }
}

/// Acquires a `BumpArena` backed by the EE's 16 KB zero-wait-state Scratchpad RAM (`0x7000_0000`).
///
/// # Safety
/// Caller must ensure no aliasing references to Scratchpad RAM exist concurrently.
#[cfg(target_arch = "mips")]
pub unsafe fn scratchpad_arena<'a>() -> BumpArena<'a> {
    use crate::mmio::{SCRATCHPAD_BASE, SCRATCHPAD_SIZE};
    let qword_count = SCRATCHPAD_SIZE / core::mem::size_of::<Qword>();
    let slice = unsafe { core::slice::from_raw_parts_mut(SCRATCHPAD_BASE as *mut Qword, qword_count) };
    BumpArena::from_qwords(slice)
}
