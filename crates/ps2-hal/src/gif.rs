//! Graphics Interface (GIF) registers, 128-bit GIFtag encoder, and safe zero-copy packet builder.

use ps2_formats::Qword;

use crate::gs_regs::GsReg;

pub const GIF_CTRL: usize = 0x1000_3000;
pub const GIF_STAT: usize = 0x1000_3020;
pub const GIF_FIFO: usize = 0x1000_6000;

/// GIF `REGS` nibble code `0x0E`: Address + Data (`A+D`) register write mode.
pub const GIF_REG_AD: u8 = 0x0E;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GifMode {
    Packed = 0,
    Reglist = 1,
    Image = 2,
}

/// 128-bit aligned GIF packet header (`GIFtag`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GifTag(Qword);

impl GifTag {
    #[inline]
    pub const fn new(
        nloop: u16,
        eop: bool,
        pre: bool,
        prim: u16,
        mode: GifMode,
        nreg: u8,
        regs: u64,
    ) -> Self {
        let lo = ((nloop as u64) & 0x7FFF)
            | ((eop as u64) << 15)
            | ((pre as u64) << 46)
            | (((prim as u64) & 0x7FF) << 47)
            | (((mode as u64) & 0x3) << 58)
            | (((nreg as u64) & 0xF) << 60);
        Self(Qword::from_u64_pair(lo, regs))
    }

    /// Standard `PACKED` `A+D` GIFtag for `nloop` general-register writes.
    #[inline]
    pub const fn packed_ad(nloop: u16, eop: bool) -> Self {
        Self::new(nloop, eop, false, 0, GifMode::Packed, 1, GIF_REG_AD as u64)
    }

    #[inline]
    pub const fn as_qword(self) -> Qword {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PacketOverflow;

/// Fixed-capacity, 16-byte aligned `A+D` GIF packet builder (zero heap allocation).
/// Slot 0 is reserved for the `GIFtag`; slots `1..N` store `A+D` quadwords.
#[repr(C, align(16))]
pub struct GifPacket<const N: usize> {
    buf: [Qword; N],
    count: usize,
}

impl<const N: usize> GifPacket<N> {
    pub const fn new() -> Self {
        Self {
            buf: [Qword::ZERO; N],
            count: 0,
        }
    }

    /// Initializes a zeroed `GifPacket<N>` directly in-place without allocating `N * 16` bytes on the stack.
    ///
    /// # Safety
    /// `dst` must be valid, 16-byte aligned, and writable for `size_of::<Self>()` bytes.
    pub unsafe fn init_in_place(dst: *mut Self) {
        unsafe { core::ptr::write_bytes(dst, 0, 1) };
    }

    /// Safe placement constructor writing a zeroed `GifPacket<N>` directly into `dst`.
    pub fn init_in_place_slot(dst: &mut core::mem::MaybeUninit<Self>) -> &mut Self {
        // Safety: `GifPacket<N>` is valid when all-zero (`Qword::ZERO` and `count == 0`).
        unsafe {
            core::ptr::write_bytes(dst.as_mut_ptr(), 0, 1);
            dst.assume_init_mut()
        }
    }

    pub fn clear(&mut self) {
        self.count = 0;
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.count
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    #[inline]
    pub const fn remaining(&self) -> usize {
        N.saturating_sub(1).saturating_sub(self.count)
    }

    /// Appends one `(data, register_id)` `A+D` quadword to the packet.
    /// Enforces both buffer capacity and the GS hardware 15-bit `NLOOP` limit (`<= 32767`).
    pub fn push_ad(&mut self, reg: GsReg, data: u64) -> Result<(), PacketOverflow> {
        let slot = self.count + 1;
        if slot >= N || self.count >= 0x7FFF {
            return Err(PacketOverflow);
        }
        self.buf[slot] = Qword::from_u64_pair(data, reg as u64);
        self.count += 1;
        Ok(())
    }

    /// Finalizes slot 0 with an `EOP=1` `PACKED A+D` GIFtag and returns the DMA-ready qword slice.
    pub fn finish_eop(&mut self) -> &[Qword] {
        if N == 0 {
            return &[];
        }
        self.buf[0] = GifTag::packed_ad(self.count as u16, true).as_qword();
        &self.buf[..=self.count]
    }
}

impl<const N: usize> Default for GifPacket<N> {
    fn default() -> Self {
        Self::new()
    }
}
