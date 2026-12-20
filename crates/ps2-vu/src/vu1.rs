//! VU1 Micro Memory (16 KB) program manager & Data Memory (16 KB = 1024 qwords) double-buffer planner.

use ps2_dma::chain::{DmaChainBuilder, DmaError};
use ps2_dma::vif::VifCode;
use ps2_formats::Qword;

/// VU1 Data Memory size in 128-bit quadwords (16 KB / 16 B = 1024 qwords).
pub const VU1_DATA_MEM_QWORDS: u16 = 1024;
/// VU1 Micro Memory capacity in 64-bit Upper+Lower instruction pairs (16 KB / 8 B = 2048).
pub const VU1_MICRO_MEM_INSNS: u16 = 2048;
/// Maximum 64-bit instructions transferred by a single `VIF1 MPG` packet (`NUM = 0` means 256).
pub const VIF_MPG_MAX_INSNS: usize = 256;

/// Verified VU1 double-buffer memory partitioning (`BASE`, `OFFSET`, and safe batch vertex count).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vu1DoubleBufferLayout {
    pub base: u16,
    pub offset: u16,
    pub max_vertices_per_batch: u16,
}

impl Vu1DoubleBufferLayout {
    /// Computes an exact non-overlapping double-buffer layout inside VU1's 1024-qword Data Memory.
    ///
    /// - `reserved_constants_qw`: constants held at `[0..base)` (e.g., MVP matrix + light matrix).
    /// - `qwords_per_vertex`: total input + output qwords per vertex inside one half-buffer.
    /// - `batch_header_qw`: fixed GIFtag / metadata qwords per half-buffer.
    pub const fn compute(
        reserved_constants_qw: u16,
        qwords_per_vertex: u16,
        batch_header_qw: u16,
    ) -> Option<Self> {
        if qwords_per_vertex == 0 || reserved_constants_qw >= VU1_DATA_MEM_QWORDS {
            return None;
        }
        let available = VU1_DATA_MEM_QWORDS - reserved_constants_qw;
        let offset = available / 2;
        if offset <= batch_header_qw {
            return None;
        }
        let max_vertices_per_batch = (offset - batch_header_qw) / qwords_per_vertex;
        if max_vertices_per_batch == 0 {
            return None;
        }
        Some(Self {
            base: reserved_constants_qw,
            offset,
            max_vertices_per_batch,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vu1ProgramSlot {
    pub id: u16,
    pub addr_8byte: u16,
    pub len_64bit: u16,
    pub resident: bool,
}

/// Tracks multiple resident VU1 microprograms in the 16 KB VU1 Micro Memory to prevent redundant `MPG` stalls.
pub struct Vu1ProgramManager<const SLOTS: usize> {
    slots: [Option<Vu1ProgramSlot>; SLOTS],
}

impl<const SLOTS: usize> Vu1ProgramManager<SLOTS> {
    pub const fn new() -> Self {
        Self {
            slots: [None; SLOTS],
        }
    }

    /// Registers a microprogram slot if it fits in VU1 Micro Memory (2048 64-bit instructions)
    /// without duplicating `id` or overlapping any existing registered range.
    pub fn register(&mut self, id: u16, addr_8byte: u16, len_64bit: u16) -> Option<usize> {
        let end = (addr_8byte as u32).checked_add(len_64bit as u32)?;
        if len_64bit == 0 || end > VU1_MICRO_MEM_INSNS as u32 {
            return None;
        }
        let mut free_idx = None;
        for (idx, entry) in self.slots.iter().enumerate() {
            if let Some(slot) = entry {
                if slot.id == id {
                    return None;
                }
                let slot_start = slot.addr_8byte as u32;
                let slot_end = slot_start + slot.len_64bit as u32;
                if (addr_8byte as u32) < slot_end && slot_start < end {
                    return None;
                }
            } else if free_idx.is_none() {
                free_idx = Some(idx);
            }
        }
        let idx = free_idx?;
        self.slots[idx] = Some(Vu1ProgramSlot {
            id,
            addr_8byte,
            len_64bit,
            resident: false,
        });
        Some(idx)
    }

    pub fn get_slot(&self, id: u16) -> Option<usize> {
        self.slots
            .iter()
            .position(|entry| matches!(entry, Some(slot) if slot.id == id))
    }

    pub fn unregister(&mut self, id: u16) -> bool {
        if let Some(idx) = self.get_slot(id) {
            self.slots[idx] = None;
            true
        } else {
            false
        }
    }

    pub fn needs_upload(&self, id: u16) -> bool {
        let mut idx = 0;
        while idx < SLOTS {
            if let Some(slot) = self.slots[idx] {
                if slot.id == id {
                    return !slot.resident;
                }
            }
            idx += 1;
        }
        true
    }

    pub fn mark_uploaded(&mut self, slot_index: usize) {
        if let Some(slot) = self.slots.get_mut(slot_index).and_then(Option::as_mut) {
            slot.resident = true;
        }
    }

    pub fn invalidate_all(&mut self) {
        let mut idx = 0;
        while idx < SLOTS {
            if let Some(slot) = self.slots[idx].as_mut() {
                slot.resident = false;
            }
            idx += 1;
        }
    }
}

impl<const SLOTS: usize> Default for Vu1ProgramManager<SLOTS> {
    fn default() -> Self {
        Self::new()
    }
}

/// Appends one or more `VIF1 MPG` DMA chain `CNT` blocks to upload a VU1 microprogram
/// (automatically splits payloads larger than 256 64-bit instructions and pads odd-length tail
/// with `odd_pad_insn`). Returns the number of `MPG` chunks appended.
pub fn append_mpg_upload_chain_padded(
    chain: &mut DmaChainBuilder<'_>,
    mut dst_addr_8b: u16,
    insns_64bit: &[u64],
    odd_pad_insn: u64,
) -> Result<usize, DmaError> {
    if insns_64bit.is_empty() {
        return Ok(0);
    }
    if (dst_addr_8b as usize) + insns_64bit.len().next_multiple_of(2)
        > VU1_MICRO_MEM_INSNS as usize
    {
        return Err(DmaError::PayloadTooLarge);
    }

    let mut offset = 0usize;
    let mut chunks = 0usize;
    while offset < insns_64bit.len() {
        let count = (insns_64bit.len() - offset).min(VIF_MPG_MAX_INSNS);
        let padded = count.next_multiple_of(2);
        let num_field = if padded == VIF_MPG_MAX_INSNS {
            0u8
        } else {
            padded as u8
        };

        chain.begin_cnt()?;
        chain.push_vif_quad(
            if offset == 0 {
                VifCode::flushe()
            } else {
                VifCode::nop()
            },
            VifCode::nop(),
            VifCode::nop(),
            VifCode::mpg(dst_addr_8b, num_field),
        )?;

        let mut i = 0;
        while i < count {
            let lo = insns_64bit[offset + i];
            let hi = if i + 1 < count {
                insns_64bit[offset + i + 1]
            } else {
                odd_pad_insn
            };
            chain.push_qword(Qword::from_u64_pair(lo, hi))?;
            i += 2;
        }
        chain.end_cnt()?;

        dst_addr_8b = dst_addr_8b.wrapping_add(count as u16);
        offset += count;
        chunks += 1;
    }

    Ok(chunks)
}

/// Appends one or more `VIF1 MPG` DMA chain `CNT` blocks to upload a VU1 microprogram
/// (automatically splits payloads larger than 256 64-bit instructions).
/// Returns the number of `MPG` chunks appended.
pub fn append_mpg_upload_chain(
    chain: &mut DmaChainBuilder<'_>,
    dst_addr_8b: u16,
    insns_64bit: &[u64],
) -> Result<usize, DmaError> {
    append_mpg_upload_chain_padded(chain, dst_addr_8b, insns_64bit, 0)
}
