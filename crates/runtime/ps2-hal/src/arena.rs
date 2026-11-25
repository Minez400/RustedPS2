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
