//! Cooperative and thread-friendly `#![no_std]` background resource loader (`AsyncLoader`).
//!
//! Uses fixed caller-defined slot count (`MAX_TASKS`), 16-byte aligned static memory pool
//! (`Align16<[u8; POOL_BYTES]>`), generational task IDs, and first-fit block reuse so streaming
//! assets incrementally never requires a global heap allocator and immediately reclaims freed gaps.

use ps2_formats::Align16;
use ps2_io::vfs::VfsError;

#[inline]
const fn next_gen(g: u16) -> u16 {
    let n = g.wrapping_add(1);
    if n == 0 { 1 } else { n }
}

/// Generational task handle preventing stale slot reuse after [`AsyncLoader::release`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AsyncTaskId {
    index: u16,
    generation: u16,
}

impl AsyncTaskId {
    pub const INVALID: Self = Self {
        index: u16::MAX,
        generation: 0,
    };

    #[inline]
    pub const fn from_raw_parts(index: u16, generation: u16) -> Self {
        Self { index, generation }
    }

    #[inline]
    pub const fn index(self) -> usize {
        self.index as usize
    }

    #[inline]
    pub const fn generation(self) -> u16 {
        self.generation
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadStatus {
    Pending,
    Loading { bytes_read: usize, total_bytes: usize },
    Ready { bytes_len: usize },
    Failed(VfsError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsyncLoadError {
    InvalidPath,
    TooManyTasks,
    PoolExhausted,
    InvalidTask,
}

#[derive(Clone, Copy)]
struct TaskSlot {
    active: bool,
    generation: u16,
    path: [u8; 128],
    path_len: u8,
    pool_offset: usize,
    pool_alloc_len: usize,
    total_bytes: usize,
    bytes_read: usize,
    status: LoadStatus,
}

impl TaskSlot {
    const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            path: [0; 128],
            path_len: 0,
            pool_offset: 0,
            pool_alloc_len: 0,
            total_bytes: 0,
            bytes_read: 0,
            status: LoadStatus::Pending,
        }
    }
}

pub struct AsyncLoader<const MAX_TASKS: usize, const POOL_BYTES: usize> {
    slots: [TaskSlot; MAX_TASKS],
    pool: Align16<[u8; POOL_BYTES]>,
}

impl<const MAX_TASKS: usize, const POOL_BYTES: usize> AsyncLoader<MAX_TASKS, POOL_BYTES> {
    pub const fn new() -> Self {
        Self {
            slots: [TaskSlot::empty(); MAX_TASKS],
            pool: Align16::new([0; POOL_BYTES]),
        }
    }

    /// Safe in-place initialization directly into a `MaybeUninit<Self>` slot (keeps `POOL_BYTES` off EE stack).
    pub fn init_in_place_slot(dst: &mut core::mem::MaybeUninit<Self>) -> &mut Self {
        // Safety: `init_in_place` initializes every field of `AsyncLoader`.
        unsafe {
            Self::init_in_place(dst.as_mut_ptr());
            dst.assume_init_mut()
        }
    }

    /// Initializes `AsyncLoader` directly in-place at `dst` without allocating `POOL_BYTES` on stack.
    ///
    /// # Safety
    /// `dst` must be valid, properly aligned, and writable for `size_of::<Self>()` bytes.
    pub unsafe fn init_in_place(dst: *mut Self) {
        let mut i = 0;
        while i < MAX_TASKS {
            unsafe { core::ptr::addr_of_mut!((*dst).slots[i]).write(TaskSlot::empty()) };
            i += 1;
        }
        unsafe {
            core::ptr::addr_of_mut!((*dst).pool)
                .cast::<u8>()
                .write_bytes(0, POOL_BYTES);
        }
    }

    /// Finds the lowest 16-byte-aligned `[offset..offset + aligned_len)` interval not overlapping
    /// any currently active task block (first-fit reclamation without waiting for full drain).
    fn find_free_block(&self, aligned_len: usize) -> Option<usize> {
        if aligned_len == 0 {
            return Some(0);
        }
        if aligned_len > POOL_BYTES {
            return None;
        }
        let mut used = [(0usize, 0usize); MAX_TASKS];
        let mut count = 0usize;
        for slot in &self.slots {
            if slot.active && slot.pool_alloc_len > 0 {
                used[count] = (slot.pool_offset, slot.pool_offset + slot.pool_alloc_len);
                count += 1;
            }
        }
        // Insertion sort active intervals by start offset (`MAX_TASKS` is small, zero alloc).
        for i in 1..count {
            let key = used[i];
            let mut j = i;
            while j > 0 && used[j - 1].0 > key.0 {
                used[j] = used[j - 1];
                j -= 1;
            }
            used[j] = key;
        }
        let mut cursor = 0usize;
        for &(start, end) in &used[..count] {
            if cursor.checked_add(aligned_len).is_some_and(|e| e <= start) {
                return Some(cursor);
            }
            if end > cursor {
                cursor = (end + 15) & !15;
            }
        }
        cursor
            .checked_add(aligned_len)
            .filter(|&end| end <= POOL_BYTES)
            .map(|_| cursor)
    }

    pub fn enqueue(
        &mut self,
        path: &str,
        expected_bytes: usize,
    ) -> Result<AsyncTaskId, AsyncLoadError> {
        let pbytes = path.as_bytes();
        if pbytes.is_empty() || pbytes.len() > 128 {
            return Err(AsyncLoadError::InvalidPath);
        }
        let aligned_len = expected_bytes
            .checked_add(15)
            .ok_or(AsyncLoadError::PoolExhausted)?
            & !15;
        let slot_idx = self
            .slots
            .iter()
            .position(|s| !s.active)
            .ok_or(AsyncLoadError::TooManyTasks)?;
        let pool_offset = self
            .find_free_block(aligned_len)
            .ok_or(AsyncLoadError::PoolExhausted)?;

        let generation = self.slots[slot_idx].generation;
        let mut slot = TaskSlot::empty();
        slot.active = true;
        slot.generation = generation;
        slot.path[..pbytes.len()].copy_from_slice(pbytes);
        slot.path_len = pbytes.len() as u8;
        slot.pool_offset = pool_offset;
        slot.pool_alloc_len = aligned_len;
        slot.total_bytes = expected_bytes;
        slot.status = if expected_bytes == 0 {
            LoadStatus::Ready { bytes_len: 0 }
        } else {
            LoadStatus::Pending
        };
        self.slots[slot_idx] = slot;
        Ok(AsyncTaskId::from_raw_parts(slot_idx as u16, generation))
    }

    #[inline]
    fn get_slot(&self, id: AsyncTaskId) -> Option<&TaskSlot> {
        self.slots
            .get(id.index())
            .filter(|s| s.active && s.generation == id.generation())
    }

    #[inline]
    fn get_slot_mut(&mut self, id: AsyncTaskId) -> Option<&mut TaskSlot> {
        self.slots
            .get_mut(id.index())
            .filter(|s| s.active && s.generation == id.generation())
    }

    /// Reads up to `budget_bytes` for `id` via `read_chunk(offset, dst)`.
    pub fn step_task<F>(
        &mut self,
        id: AsyncTaskId,
        budget_bytes: usize,
        mut read_chunk: F,
    ) -> Result<usize, AsyncLoadError>
    where
        F: FnMut(usize, &mut [u8]) -> Result<usize, VfsError>,
    {
        let idx = id.index();
        let Some(slot) = self
            .slots
            .get_mut(idx)
            .filter(|s| s.active && s.generation == id.generation())
        else {
            return Err(AsyncLoadError::InvalidTask);
        };
        if matches!(slot.status, LoadStatus::Ready { .. } | LoadStatus::Failed(_)) {
            return Ok(0);
        }
        let rem = slot.total_bytes.saturating_sub(slot.bytes_read);
        let want = rem.min(budget_bytes.max(1));
        let dst_start = slot.pool_offset + slot.bytes_read;
        let dst_end = dst_start + want;
        match read_chunk(slot.bytes_read, &mut self.pool.get_mut()[dst_start..dst_end]) {
            Ok(raw_n) => {
                // Clamp returned byte count to `want` so misbehaving readers cannot skip unwritten bytes.
                let n = raw_n.min(want);
                slot.bytes_read = (slot.bytes_read + n).min(slot.total_bytes);
                if slot.bytes_read >= slot.total_bytes || n == 0 {
                    slot.status = LoadStatus::Ready {
                        bytes_len: slot.bytes_read,
                    };
                } else {
                    slot.status = LoadStatus::Loading {
                        bytes_read: slot.bytes_read,
                        total_bytes: slot.total_bytes,
                    };
                }
                Ok(n)
            }
            Err(err) => {
                slot.status = LoadStatus::Failed(err);
                Ok(0)
            }
        }
    }

    pub fn path(&self, id: AsyncTaskId) -> Option<&str> {
        let slot = self.get_slot(id)?;
        core::str::from_utf8(&slot.path[..slot.path_len as usize]).ok()
    }

    pub fn status(&self, id: AsyncTaskId) -> Option<LoadStatus> {
        self.get_slot(id).map(|s| s.status)
    }

    pub fn is_ready(&self, id: AsyncTaskId) -> bool {
        matches!(self.status(id), Some(LoadStatus::Ready { .. }))
    }

    pub fn progress(&self, id: AsyncTaskId) -> f32 {
        match self.status(id) {
            Some(LoadStatus::Pending) => 0.0,
            Some(LoadStatus::Loading {
                bytes_read,
                total_bytes,
            }) => {
                if total_bytes == 0 {
                    1.0
                } else {
                    bytes_read as f32 / total_bytes as f32
                }
            }
            Some(LoadStatus::Ready { .. }) => 1.0,
            Some(LoadStatus::Failed(_)) | None => 0.0,
        }
    }

    pub fn bytes(&self, id: AsyncTaskId) -> Option<&[u8]> {
        let slot = self.get_slot(id)?;
        match slot.status {
            LoadStatus::Ready { bytes_len } => {
                Some(&self.pool.get()[slot.pool_offset..slot.pool_offset + bytes_len])
            }
            _ => None,
        }
    }

    /// Releases a task slot, bumps its generation, and immediately makes its pool block reusable.
    pub fn release(&mut self, id: AsyncTaskId) {
        if let Some(slot) = self.get_slot_mut(id) {
            let next_g = next_gen(slot.generation);
            *slot = TaskSlot::empty();
            slot.generation = next_g;
        }
    }
}

impl<const MAX_TASKS: usize, const POOL_BYTES: usize> Default
    for AsyncLoader<MAX_TASKS, POOL_BYTES>
{
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn async_loader_reclaims_freed_gaps_and_rejects_stale_handles() {
        let mut loader: AsyncLoader<4, 128> = AsyncLoader::new();
        let a = loader.enqueue("a.bin", 64).unwrap();
        let b = loader.enqueue("b.bin", 64).unwrap();
        assert_eq!(loader.enqueue("c.bin", 16), Err(AsyncLoadError::PoolExhausted));

        // Releasing `a` immediately reclaims [0..64) even while `b` remains active!
        loader.release(a);
        assert!(loader.status(a).is_none());
        let c = loader.enqueue("c.bin", 48).unwrap();
        assert_eq!(c.index(), a.index());
        assert_ne!(c.generation(), a.generation());
        assert!(loader.status(a).is_none());

        // Over-reporting `read_chunk` is clamped safely to `want`.
        let stepped = loader
            .step_task(c, 16, |_off, dst| {
                dst.fill(0x5A);
                Ok(9999)
            })
            .unwrap();
        assert_eq!(stepped, 16);
        assert_eq!(
            loader.status(c),
            Some(LoadStatus::Loading {
                bytes_read: 16,
                total_bytes: 48
            })
        );
        loader.release(b);
        loader.release(c);
    }
}
