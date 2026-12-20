//! PlayStation 2 VIF0 / VIF1 32-bit VIFcode encoders (verified against `ps2tek` / `ps2sdk`).

/// VIF `UNPACK` `vn`/`vl` format codes (lower 4 bits ORed onto base CMD `0x60`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnpackFormat {
    S32 = 0x0,
    S16 = 0x1,
    S8 = 0x2,
    V2_32 = 0x4,
    V2_16 = 0x5,
    V2_8 = 0x6,
    V3_32 = 0x8,
    V3_16 = 0x9,
    V3_8 = 0xA,
    V4_32 = 0xC,
    V4_16 = 0xD,
    V4_8 = 0xE,
    V4_5 = 0xF,
}

/// A 32-bit VIF command word (`CMD[31:24] | NUM[23:16] | IMM[15:0]`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VifCode(u32);

impl VifCode {
    #[inline]
    pub const fn encode(cmd: u8, num: u8, imm: u16) -> Self {
        Self(((cmd as u32) << 24) | ((num as u32) << 16) | (imm as u32))
    }

    #[inline]
    pub const fn raw(self) -> u32 {
        self.0
    }

    #[inline]
    pub const fn nop() -> Self {
        Self::encode(0x00, 0, 0)
    }

    /// Sets VIF `CYCLE` register (`WL` in high byte, `CL` in low byte).
    #[inline]
    pub const fn stcycl(cl: u8, wl: u8) -> Self {
        Self::encode(0x01, 0, ((wl as u16) << 8) | (cl as u16))
    }

    /// Sets VIF1 `OFFSET` register (double-buffer stride in VU1 quadwords).
    #[inline]
    pub const fn offset(offset_qw: u16) -> Self {
        Self::encode(0x02, 0, offset_qw & 0x3FF)
    }

    /// Sets VIF1 `BASE` register (double-buffer base address in VU1 quadwords).
    #[inline]
    pub const fn base(base_qw: u16) -> Self {
        Self::encode(0x03, 0, base_qw & 0x3FF)
    }

    /// Sets `ITOPS` register (passed to VU via `XITOP` instruction).
    #[inline]
    pub const fn itop(addr: u16) -> Self {
        Self::encode(0x04, 0, addr & 0x3FF)
    }

    /// Waits for current VU microprogram to finish (`FLUSHE`).
    #[inline]
    pub const fn flushe() -> Self {
        Self::encode(0x10, 0, 0)
    }

    /// Waits for VU1 microprogram and GIF Path 1/2 to finish (`FLUSH`, VIF1 only).
    #[inline]
    pub const fn flush() -> Self {
        Self::encode(0x11, 0, 0)
    }

    /// Waits for VU1 microprogram and all GIF Paths 1/2/3 to finish (`FLUSHA`, VIF1 only).
    #[inline]
    pub const fn flusha() -> Self {
        Self::encode(0x13, 0, 0)
    }

    /// Starts VU microprogram execution at `addr_8byte` (address in 64-bit instruction units).
    #[inline]
    pub const fn mscal(addr_8byte: u16) -> Self {
        Self::encode(0x14, 0, addr_8byte)
    }

    /// Resumes paused VU microprogram (`MSCNT`).
    #[inline]
    pub const fn mscnt() -> Self {
        Self::encode(0x17, 0, 0)
    }

    /// Uploads `num_64bit` 64-bit instructions (0 means 256) to VU Micro Memory at `addr_8byte`.
    #[inline]
    pub const fn mpg(addr_8byte: u16, num_64bit: u8) -> Self {
        Self::encode(0x4A, num_64bit, addr_8byte)
    }

    /// Streams `qwc` quadwords directly from VIF1 to GIF via **Path 2** (`DIRECT`, 0 = 65536).
    #[inline]
    pub const fn direct(qwc: u16) -> Self {
        Self::encode(0x50, 0, qwc)
    }

    /// Same as `DIRECT` but stalls until Path 3 finishes (`DIRECTHL`).
    #[inline]
    pub const fn directhl(qwc: u16) -> Self {
        Self::encode(0x51, 0, qwc)
    }

    /// Hardware-decompressed transfer into VU Data Memory (`UNPACK`).
    /// `num = 0` means 256 elements; `addr_qw` is in VU quadwords `[0..1023]`.
    #[inline]
    pub const fn unpack(
        fmt: UnpackFormat,
        num: u8,
        addr_qw: u16,
        unsigned: bool,
        tops_relative: bool,
        mask: bool,
    ) -> Self {
        let cmd = 0x60 | ((mask as u8) << 4) | (fmt as u8);
        let imm = (addr_qw & 0x3FF) | ((unsigned as u16) << 14) | ((tops_relative as u16) << 15);
        Self::encode(cmd, num, imm)
    }
}
