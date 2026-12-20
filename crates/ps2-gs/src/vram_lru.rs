//! Dynamic Free-List + LRU VRAM Texture Block Pool (`#![no_std]`, zero heap allocation).
//!
//! Complements [`crate::vram::VramAllocator`]: display buffers (`FB0`, `FB1`, `ZBUF`) occupy
//! `[0 .. base_block)`, while [`VramBlockPool`] manages `[base_block .. 16384)` with automatic
//! adjacent free-range coalescing, generational handles (preventing ABA stale-handle bugs),
//! and non-destructive least-recently-used eviction.

use crate::vram::GS_VRAM_TOTAL_BLOCKS;

/// Generational handle to a live allocation in [`VramBlockPool`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VramPoolHandle {
    index: u16,
    generation: u16,
}

impl VramPoolHandle {
    #[inline]
    pub const fn index(self) -> u16 {
        self.index
    }

    #[inline]
    pub const fn generation(self) -> u16 {
        self.generation
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VramPoolError {
    InvalidBase,
    InvalidSize,
    DuplicateKey,
    PoolTableFull,
    OutOfVram,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VramAllocation {
    pub tbp: u16,
    pub blocks: u16,
    pub key: u64,
    pub last_used_frame: u64,
}

#[derive(Clone, Copy, Debug)]
struct PoolSlot {
    active: bool,
    generation: u16,
    start: u16,
    blocks: u16,
    key: u64,
    last_used_frame: u64,
    pinned: bool,
}

impl PoolSlot {
    const EMPTY: Self = Self {
        active: false,
        generation: 1,
        start: 0,
        blocks: 0,
        key: 0,
        last_used_frame: 0,
        pinned: false,
    };
}

#[derive(Clone, Copy, Debug)]
struct FreeSpan {
    valid: bool,
    start: u16,
    blocks: u16,
}

impl FreeSpan {
    const EMPTY: Self = Self {
        valid: false,
        start: 0,
        blocks: 0,
    };
}

/// Fixed-capacity free-list + LRU block pool over dynamic GS texture VRAM `[base_block..16384)`.
pub struct VramBlockPool<const MAX_SLOTS: usize> {
    base_block: u16,
    slots: [PoolSlot; MAX_SLOTS],
    free_spans: [FreeSpan; MAX_SLOTS],
}

impl<const MAX_SLOTS: usize> VramBlockPool<MAX_SLOTS> {
    pub fn new_above(base_block: u16) -> Result<Self, VramPoolError> {
        if base_block >= GS_VRAM_TOTAL_BLOCKS || MAX_SLOTS == 0 {
            return Err(VramPoolError::InvalidBase);
        }
        let mut free_spans = [FreeSpan::EMPTY; MAX_SLOTS];
        free_spans[0] = FreeSpan {
            valid: true,
            start: base_block,
            blocks: GS_VRAM_TOTAL_BLOCKS - base_block,
        };
        Ok(Self {
            base_block,
            slots: [PoolSlot::EMPTY; MAX_SLOTS],
            free_spans,
        })
    }

    #[inline]
    pub const fn base_block(&self) -> u16 {
        self.base_block
    }

    pub fn free_blocks(&self) -> u16 {
        let mut total = 0u16;
        for span in &self.free_spans {
            if span.valid {
                total = total.saturating_add(span.blocks);
            }
        }
        total
    }

    #[inline]
    fn slot_ref(&self, handle: VramPoolHandle) -> Option<&PoolSlot> {
        self.slots
            .get(handle.index as usize)
            .filter(|s| s.active && s.generation == handle.generation)
    }

    #[inline]
    fn slot_mut(&mut self, handle: VramPoolHandle) -> Option<&mut PoolSlot> {
        self.slots
            .get_mut(handle.index as usize)
            .filter(|s| s.active && s.generation == handle.generation)
    }

    pub fn get(&self, handle: VramPoolHandle) -> Option<VramAllocation> {
        let slot = self.slot_ref(handle)?;
        Some(VramAllocation {
            tbp: slot.start,
            blocks: slot.blocks,
            key: slot.key,
            last_used_frame: slot.last_used_frame,
        })
    }

    pub fn find_by_key(&self, key: u64) -> Option<VramPoolHandle> {
        self.slots
            .iter()
            .enumerate()
            .find(|(_, s)| s.active && s.key == key)
            .map(|(idx, s)| VramPoolHandle {
                index: idx as u16,
                generation: s.generation,
            })
    }

    pub fn touch(&mut self, handle: VramPoolHandle, frame: u64) {
        if let Some(slot) = self.slot_mut(handle) {
            slot.last_used_frame = frame;
        }
    }

    pub fn set_pinned(&mut self, handle: VramPoolHandle, pinned: bool) {
        if let Some(slot) = self.slot_mut(handle) {
            slot.pinned = pinned;
        }
    }

    /// Allocates `blocks` using first-fit from coalesced free spans (rejects duplicate `key`s).
    pub fn alloc(
        &mut self,
        blocks: u16,
        key: u64,
        frame: u64,
    ) -> Result<VramPoolHandle, VramPoolError> {
        if blocks == 0 {
            return Err(VramPoolError::InvalidSize);
        }
        if self.find_by_key(key).is_some() {
            return Err(VramPoolError::DuplicateKey);
        }
        let slot_idx = self
            .slots
            .iter()
            .position(|s| !s.active)
            .ok_or(VramPoolError::PoolTableFull)?;

        // Pick the lowest-address free span that fits `blocks` cleanly.
        let mut best_span: Option<usize> = None;
        for (i, span) in self.free_spans.iter().enumerate() {
            if span.valid && span.blocks >= blocks {
                let better = match best_span {
                    None => true,
                    Some(prev) => span.start < self.free_spans[prev].start,
                };
                if better {
                    best_span = Some(i);
                }
            }
        }

        let span_idx = best_span.ok_or(VramPoolError::OutOfVram)?;
        let alloc_start = self.free_spans[span_idx].start;
        if self.free_spans[span_idx].blocks == blocks {
            self.free_spans[span_idx] = FreeSpan::EMPTY;
        } else {
            self.free_spans[span_idx].start += blocks;
            self.free_spans[span_idx].blocks -= blocks;
        }

        let gen = self.slots[slot_idx].generation;
        self.slots[slot_idx] = PoolSlot {
            active: true,
            generation: gen,
            start: alloc_start,
            blocks,
            key,
            last_used_frame: frame,
            pinned: false,
        };
        Ok(VramPoolHandle {
            index: slot_idx as u16,
            generation: gen,
        })
    }

    /// Frees `handle`'s block span back into the pool, bumps its generation, and coalesces adjacent free spans.
    pub fn free(&mut self, handle: VramPoolHandle) -> bool {
        let Some(slot) = self.slot_mut(handle) else {
            return false;
        };
        let mut start = slot.start;
        let mut blocks = slot.blocks;
        let next_gen = slot.generation.wrapping_add(1).max(1);
        *slot = PoolSlot {
            generation: next_gen,
            ..PoolSlot::EMPTY
        };
        self.insert_and_coalesce(&mut start, &mut blocks);
        true
    }

    fn insert_and_coalesce(&mut self, start: &mut u16, blocks: &mut u16) {
        // Repeatedly absorb any existing adjacent free span (either left or right).
        loop {
            let mut merged_any = false;
            let end = *start + *blocks;
            for span in &mut self.free_spans {
                if !span.valid {
                    continue;
                }
                let span_end = span.start + span.blocks;
                if span_end == *start {
                    *start = span.start;
                    *blocks += span.blocks;
                    *span = FreeSpan::EMPTY;
                    merged_any = true;
                    break;
                } else if end == span.start {
                    *blocks += span.blocks;
                    *span = FreeSpan::EMPTY;
                    merged_any = true;
                    break;
                }
            }
            if !merged_any {
                break;
            }
        }
        if let Some(empty) = self.free_spans.iter_mut().find(|s| !s.valid) {
            *empty = FreeSpan {
                valid: true,
                start: *start,
                blocks: *blocks,
            };
        }
    }

    /// Checks whether a contiguous span of `blocks` can exist even if ALL unpinned slots are evicted
    /// (preventing destructive wipe of the cache when pinned allocations split VRAM).
    fn can_fit_after_evicting_unpinned(&self, blocks: u16) -> Result<(), VramPoolError> {
        let has_free_or_evictable_slot = self.slots.iter().any(|s| !s.active || !s.pinned);
        if !has_free_or_evictable_slot {
            return Err(VramPoolError::PoolTableFull);
        }
        // Walk sorted pinned intervals starting from `base_block` to find the largest possible gap.
        let mut cursor = self.base_block;
        loop {
            let mut next_pinned: Option<(u16, u16)> = None;
            for s in &self.slots {
                if s.active && s.pinned && s.start >= cursor {
                    match next_pinned {
                        None => next_pinned = Some((s.start, s.blocks)),
                        Some((best_start, _)) if s.start < best_start => {
                            next_pinned = Some((s.start, s.blocks));
                        }
                        _ => {}
                    }
                }
            }
            match next_pinned {
                Some((p_start, p_len)) => {
                    if p_start.saturating_sub(cursor) >= blocks {
                        return Ok(());
                    }
                    cursor = p_start.saturating_add(p_len);
                }
                None => {
                    if GS_VRAM_TOTAL_BLOCKS.saturating_sub(cursor) >= blocks {
                        return Ok(());
                    }
                    return Err(VramPoolError::OutOfVram);
                }
            }
        }
    }

    /// Allocates `blocks`, evicting non-pinned least-recently-used allocations until a contiguous
    /// region fits. Never evicts anything if pinned fragmentation makes the request impossible.
    pub fn alloc_or_evict_lru(
        &mut self,
        blocks: u16,
        key: u64,
        frame: u64,
        mut on_evict: impl FnMut(u64),
    ) -> Result<(VramPoolHandle, usize), VramPoolError> {
        if blocks == 0 {
            return Err(VramPoolError::InvalidSize);
        }
        if self.find_by_key(key).is_some() {
            return Err(VramPoolError::DuplicateKey);
        }
        self.can_fit_after_evicting_unpinned(blocks)?;
        let mut evicted_count = 0usize;
        loop {
            match self.alloc(blocks, key, frame) {
                Ok(handle) => return Ok((handle, evicted_count)),
                Err(VramPoolError::OutOfVram) | Err(VramPoolError::PoolTableFull) => {
                    let mut oldest_idx: Option<usize> = None;
                    for (idx, slot) in self.slots.iter().enumerate() {
                        if slot.active && !slot.pinned {
                            let is_older = match oldest_idx {
                                None => true,
                                Some(prev) => {
                                    slot.last_used_frame < self.slots[prev].last_used_frame
                                }
                            };
                            if is_older {
                                oldest_idx = Some(idx);
                            }
                        }
                    }
                    let Some(victim) = oldest_idx else {
                        return Err(if self.slots.iter().all(|s| s.active) {
                            VramPoolError::PoolTableFull
                        } else {
                            VramPoolError::OutOfVram
                        });
                    };
                    let victim_key = self.slots[victim].key;
                    let victim_handle = VramPoolHandle {
                        index: victim as u16,
                        generation: self.slots[victim].generation,
                    };
                    let _ = self.free(victim_handle);
                    on_evict(victim_key);
                    evicted_count += 1;
                }
                Err(other) => return Err(other),
            }
        }
    }
}
