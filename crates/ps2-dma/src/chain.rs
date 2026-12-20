//! Zero-copy 16-byte aligned EE DMA Source-Chain builder (`CNT`, `REF`, `NEXT`, `END`).

use ps2_formats::Qword;
use ps2_hal::dmac::{DmaTag, DmaTagId};

use crate::vif::VifCode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmaError {
    BufferFull,
    CntBlockAlreadyOpen,
    NoOpenCntBlock,
    UnclosedCntBlock,
    PayloadTooLarge,
}

/// Builds a 16-byte aligned EE DMA Source Chain in caller-owned `Qword` storage
/// (e.g. `FrameArena`, UCAB buffer, or 16 KB Scratchpad RAM).
pub struct DmaChainBuilder<'a> {
    buf: &'a mut [Qword],
    len: usize,
    open_cnt_index: Option<usize>,
}

impl<'a> DmaChainBuilder<'a> {
    #[inline]
    pub fn new(storage: &'a mut [Qword]) -> Self {
        Self {
            buf: storage,
            len: 0,
            open_cnt_index: None,
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.len = 0;
        self.open_cnt_index = None;
    }

    #[inline]
    pub fn qword_len(&self) -> usize {
        self.len
    }

    /// Saves the current builder state (`len`, `open_cnt_index`) so multi-step appends can roll back atomically on error.
    #[inline]
    pub fn checkpoint(&self) -> (usize, Option<usize>) {
        (self.len, self.open_cnt_index)
    }

    /// Restores a previously saved [`Self::checkpoint`].
    #[inline]
    pub fn restore(&mut self, checkpoint: (usize, Option<usize>)) {
        self.len = checkpoint.0.min(self.buf.len());
        self.open_cnt_index = checkpoint.1;
    }

    /// Reserves a `DMA CNT` tag slot whose `QWC` will be backpatched by `end_cnt()`.
    pub fn begin_cnt(&mut self) -> Result<(), DmaError> {
        if self.open_cnt_index.is_some() {
            return Err(DmaError::CntBlockAlreadyOpen);
        }
        if self.len >= self.buf.len() {
            return Err(DmaError::BufferFull);
        }
        self.open_cnt_index = Some(self.len);
        self.buf[self.len] = Qword::ZERO;
        self.len += 1;
        Ok(())
    }

    /// Appends one raw 128-bit quadword to the current chain / open `CNT` block.
    #[inline]
    pub fn push_qword(&mut self, qw: Qword) -> Result<(), DmaError> {
        if self.len >= self.buf.len() {
            return Err(DmaError::BufferFull);
        }
        self.buf[self.len] = qw;
        self.len += 1;
        Ok(())
    }

    /// Appends four 32-bit words (typically VIFcodes) as one aligned quadword.
    #[inline]
    pub fn push_vif_quad(&mut self, w0: VifCode, w1: VifCode, w2: VifCode, w3: VifCode) -> Result<(), DmaError> {
        self.push_qword(Qword::from_u32_quad(w0.raw(), w1.raw(), w2.raw(), w3.raw()))
    }

    /// Closes the active `CNT` block and backpatches its exact quadword count.
    pub fn end_cnt(&mut self) -> Result<(), DmaError> {
        let Some(tag_idx) = self.open_cnt_index else {
            return Err(DmaError::NoOpenCntBlock);
        };
        let payload_qwc = self.len - tag_idx - 1;
        if payload_qwc > u16::MAX as usize {
            return Err(DmaError::PayloadTooLarge);
        }
        self.open_cnt_index = None;
        self.buf[tag_idx] = DmaTag::cnt(payload_qwc as u16).as_qword();
        Ok(())
    }

    /// Appends a zero-copy `DMA REF` tag pointing to `phys_addr` (16-byte aligned EE RAM or SPR).
    pub fn push_ref(&mut self, phys_addr: u32, qwc: u16, spr: bool) -> Result<(), DmaError> {
        if self.open_cnt_index.is_some() {
            return Err(DmaError::UnclosedCntBlock);
        }
        let tag = DmaTag::new(DmaTagId::Ref, qwc, phys_addr, false, spr);
        self.push_qword(tag.as_qword())
    }

    /// Appends a **Path 2** `VIF1 DIRECT` block inline (`CNT` -> `[NOP, NOP, NOP, DIRECT(n)]` -> GIF qwords).
    pub fn push_vif_direct_gif(&mut self, gif_qwords: &[Qword]) -> Result<(), DmaError> {
        if gif_qwords.is_empty() {
            return Ok(());
        }
        // CNT payload is `1 (VIF quad) + gif_qwords.len()`, which must fit in 16-bit DMA QWC.
        if gif_qwords.len() >= u16::MAX as usize {
            return Err(DmaError::PayloadTooLarge);
        }
        if self.open_cnt_index.is_some() {
            return Err(DmaError::UnclosedCntBlock);
        }
        if self.len + 2 + gif_qwords.len() > self.buf.len() {
            return Err(DmaError::BufferFull);
        }
        self.begin_cnt()?;
        self.push_vif_quad(
            VifCode::nop(),
            VifCode::nop(),
            VifCode::nop(),
            VifCode::direct(gif_qwords.len() as u16),
        )?;
        self.buf[self.len..self.len + gif_qwords.len()].copy_from_slice(gif_qwords);
        self.len += gif_qwords.len();
        self.end_cnt()
    }

    /// Terminates the DMA chain with a zero-payload `DMA END` tag and returns the finalized slice.
    pub fn finish_end(&mut self) -> Result<&[Qword], DmaError> {
        if self.open_cnt_index.is_some() {
            return Err(DmaError::UnclosedCntBlock);
        }
        self.push_qword(DmaTag::end(0).as_qword())?;
        Ok(&self.buf[..self.len])
    }
}
