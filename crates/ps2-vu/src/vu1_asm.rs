//! Zero-dependency `#![no_std]` PlayStation 2 VU0/VU1 64-bit VLIW instruction assembler.
//!
//! Every opcode base word and operand bitshift is verified against
//! `naken_asm/table/ps2_ee_vu.cpp` and `naken_asm/asm/ps2_ee_vu.cpp`.

use ps2_dma::chain::{DmaChainBuilder, DmaError};

/// 128-bit vector floating-point register (`VF00`..`VF31`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vf(pub u8);

/// 16-bit vector integer register (`VI00`..`VI15`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vi(pub u8);

/// 4-bit VU component write mask (`X=8, Y=4, Z=2, W=1`), stored at bits `[24:21]`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dest(pub u8);

impl Dest {
    pub const X: Self = Self(0b1000);
    pub const Y: Self = Self(0b0100);
    pub const Z: Self = Self(0b0010);
    pub const W: Self = Self(0b0001);
    pub const XY: Self = Self(0b1100);
    pub const XYZ: Self = Self(0b1110);
    pub const XYZW: Self = Self(0b1111);

    #[inline]
    pub const fn bits(self) -> u32 {
        (self.0 & 0xF) as u32
    }
}

/// Scalar component selector for VU `DIV` / `RSQRT` (`0=x, 1=y, 2=z, 3=w`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    X = 0,
    Y = 1,
    Z = 2,
    W = 3,
}

/// One 64-bit VU micro-instruction bundle (`Upper` in bits `[63:32]`, `Lower` in bits `[31:0]`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VuBundle(pub u64);

impl VuBundle {
    pub const I_BIT: u32 = 16 << 27;
    pub const E_BIT: u32 = 8 << 27;

    #[inline]
    pub const fn from_parts(upper: u32, lower: u32) -> Self {
        Self(((upper as u64) << 32) | (lower as u64))
    }

    #[inline]
    pub const fn lower(self) -> u32 {
        self.0 as u32
    }

    #[inline]
    pub const fn upper(self) -> u32 {
        (self.0 >> 32) as u32
    }

    #[inline]
    pub const fn with_e_bit(self) -> Self {
        Self::from_parts(self.upper() | Self::E_BIT, self.lower())
    }

    #[inline]
    pub const fn with_i_immediate(upper: u32, imm_f32: f32) -> Self {
        Self::from_parts(upper | Self::I_BIT, imm_f32.to_bits())
    }
}

/// VU Upper pipeline instruction constructors.
pub mod upper {
    use super::{Dest, Vf};

    #[inline]
    const fn fmac_3(base: u32, dest: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        base | (dest.bits() << 21)
            | (((ft.0 & 31) as u32) << 16)
            | (((fs.0 & 31) as u32) << 11)
            | (((fd.0 & 31) as u32) << 6)
    }

    #[inline]
    const fn fmac_acc(base: u32, dest: Dest, fs: Vf, ft: Vf) -> u32 {
        base | (dest.bits() << 21) | (((ft.0 & 31) as u32) << 16) | (((fs.0 & 31) as u32) << 11)
    }

    #[inline]
    const fn conv_2(base: u32, dest: Dest, ft: Vf, fs: Vf) -> u32 {
        base | (dest.bits() << 21) | (((ft.0 & 31) as u32) << 16) | (((fs.0 & 31) as u32) << 11)
    }

    #[inline]
    pub const fn nop() -> u32 {
        0x0000_02FF
    }
    #[inline]
    pub const fn add(d: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        fmac_3(0x0000_0028, d, fd, fs, ft)
    }
    #[inline]
    pub const fn addy(d: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        fmac_3(0x0000_0001, d, fd, fs, ft)
    }
    #[inline]
    pub const fn addz(d: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        fmac_3(0x0000_0002, d, fd, fs, ft)
    }
    #[inline]
    pub const fn addq(d: Dest, fd: Vf, fs: Vf) -> u32 {
        0x0000_0020 | (d.bits() << 21) | (((fs.0 & 31) as u32) << 11) | (((fd.0 & 31) as u32) << 6)
    }
    #[inline]
    pub const fn addi(d: Dest, fd: Vf, fs: Vf) -> u32 {
        0x0000_0022 | (d.bits() << 21) | (((fs.0 & 31) as u32) << 11) | (((fd.0 & 31) as u32) << 6)
    }
    #[inline]
    pub const fn madd(d: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        fmac_3(0x0000_0029, d, fd, fs, ft)
    }
    #[inline]
    pub const fn mul(d: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        fmac_3(0x0000_002A, d, fd, fs, ft)
    }
    #[inline]
    pub const fn mulx(d: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        fmac_3(0x0000_0018, d, fd, fs, ft)
    }
    #[inline]
    pub const fn muly(d: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        fmac_3(0x0000_0019, d, fd, fs, ft)
    }
    #[inline]
    pub const fn mulz(d: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        fmac_3(0x0000_001A, d, fd, fs, ft)
    }
    #[inline]
    pub const fn mulq(d: Dest, fd: Vf, fs: Vf) -> u32 {
        0x0000_001C | (d.bits() << 21) | (((fs.0 & 31) as u32) << 11) | (((fd.0 & 31) as u32) << 6)
    }
    #[inline]
    pub const fn muli(d: Dest, fd: Vf, fs: Vf) -> u32 {
        0x0000_001E | (d.bits() << 21) | (((fs.0 & 31) as u32) << 11) | (((fd.0 & 31) as u32) << 6)
    }
    #[inline]
    pub const fn mulax(d: Dest, fs: Vf, ft: Vf) -> u32 {
        fmac_acc(0x0000_01BC, d, fs, ft)
    }
    #[inline]
    pub const fn madday(d: Dest, fs: Vf, ft: Vf) -> u32 {
        fmac_acc(0x0000_00BD, d, fs, ft)
    }
    #[inline]
    pub const fn maddaz(d: Dest, fs: Vf, ft: Vf) -> u32 {
        fmac_acc(0x0000_00BE, d, fs, ft)
    }
    #[inline]
    pub const fn maddw(d: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        fmac_3(0x0000_000B, d, fd, fs, ft)
    }
    #[inline]
    pub const fn max(d: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        fmac_3(0x0000_002B, d, fd, fs, ft)
    }
    #[inline]
    pub const fn maxx(d: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        fmac_3(0x0000_0010, d, fd, fs, ft)
    }
    #[inline]
    pub const fn maxw(d: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        fmac_3(0x0000_0013, d, fd, fs, ft)
    }
    #[inline]
    pub const fn minix(d: Dest, fd: Vf, fs: Vf, ft: Vf) -> u32 {
        fmac_3(0x0000_0014, d, fd, fs, ft)
    }
    #[inline]
    pub const fn ftoi0(d: Dest, ft: Vf, fs: Vf) -> u32 {
        conv_2(0x0000_017C, d, ft, fs)
    }
    #[inline]
    pub const fn ftoi4(d: Dest, ft: Vf, fs: Vf) -> u32 {
        conv_2(0x0000_017D, d, ft, fs)
    }
    #[inline]
    pub const fn clipw(fs: Vf, ft: Vf) -> u32 {
        0x0000_01FF
            | (Dest::XYZ.bits() << 21)
            | (((ft.0 & 31) as u32) << 16)
            | (((fs.0 & 31) as u32) << 11)
    }
}

/// VU Lower pipeline instruction constructors.
pub mod lower {
    use super::{Dest, Field, Vf, Vi};

    #[inline]
    pub const fn nop() -> u32 {
        0x8000_033C
    }
    #[inline]
    pub const fn move_vf(d: Dest, ft: Vf, fs: Vf) -> u32 {
        0x8000_033C | (d.bits() << 21) | (((ft.0 & 31) as u32) << 16) | (((fs.0 & 31) as u32) << 11)
    }
    #[inline]
    pub const fn lq(d: Dest, ft: Vf, offset_qw: i16, base: Vi) -> u32 {
        (d.bits() << 21)
            | (((ft.0 & 31) as u32) << 16)
            | (((base.0 & 15) as u32) << 11)
            | ((offset_qw as u32) & 0x7FF)
    }
    #[inline]
    pub const fn sq(d: Dest, fs: Vf, offset_qw: i16, base: Vi) -> u32 {
        0x0200_0000
            | (d.bits() << 21)
            | (((base.0 & 15) as u32) << 16)
            | (((fs.0 & 31) as u32) << 11)
            | ((offset_qw as u32) & 0x7FF)
    }
    #[inline]
    pub const fn isw(d: Dest, vit: Vi, offset_qw: i16, base: Vi) -> u32 {
        0x0A00_0000
            | (d.bits() << 21)
            | (((vit.0 & 15) as u32) << 16)
            | (((base.0 & 15) as u32) << 11)
            | ((offset_qw as u32) & 0x7FF)
    }
    #[inline]
    pub const fn xtop(vit: Vi) -> u32 {
        0x8000_06BC | (((vit.0 & 15) as u32) << 16)
    }
    #[inline]
    pub const fn xitop(vit: Vi) -> u32 {
        0x8000_06BD | (((vit.0 & 15) as u32) << 16)
    }
    #[inline]
    pub const fn xgkick(vis: Vi) -> u32 {
        0x8000_06FC | (((vis.0 & 15) as u32) << 11)
    }
    #[inline]
    pub const fn div(fs: Vf, fs_f: Field, ft: Vf, ft_f: Field) -> u32 {
        0x8000_03BC
            | ((ft_f as u32) << 23)
            | ((fs_f as u32) << 21)
            | (((ft.0 & 31) as u32) << 16)
            | (((fs.0 & 31) as u32) << 11)
    }
    #[inline]
    pub const fn waitq() -> u32 {
        0x8000_03BF
    }
    #[inline]
    pub const fn mfir(d: Dest, ft: Vf, vis: Vi) -> u32 {
        0x8000_03FD | (d.bits() << 21) | (((ft.0 & 31) as u32) << 16) | (((vis.0 & 15) as u32) << 11)
    }
    #[inline]
    pub const fn iaddiu(vit: Vi, vis: Vi, imm15: u16) -> u32 {
        let imm = (imm15 & 0x7FFF) as u32;
        0x1000_0000
            | (((vit.0 & 15) as u32) << 16)
            | (((vis.0 & 15) as u32) << 11)
            | ((imm & 0x7800) << 10)
            | (imm & 0x7FF)
    }
    #[inline]
    pub const fn isubiu(vit: Vi, vis: Vi, imm15: u16) -> u32 {
        let imm = (imm15 & 0x7FFF) as u32;
        0x1200_0000
            | (((vit.0 & 15) as u32) << 16)
            | (((vis.0 & 15) as u32) << 11)
            | ((imm & 0x7800) << 10)
            | (imm & 0x7FF)
    }
    /// `FCSET imm24` — sets the 24-bit clipping flag register (`CLIP`).
    #[inline]
    pub const fn fcset(imm24: u32) -> u32 {
        0x2200_0000 | (imm24 & 0x00FF_FFFF)
    }
    #[inline]
    pub const fn fcand(imm24: u32) -> u32 {
        0x2400_0000 | (imm24 & 0x00FF_FFFF)
    }
    #[inline]
    pub const fn b_rel(offset_bundles: i16) -> u32 {
        0x4000_0000 | ((offset_bundles as u32) & 0x7FF)
    }
    #[inline]
    pub const fn ibeq_rel(vit: Vi, vis: Vi, offset_bundles: i16) -> u32 {
        0x5000_0000
            | (((vit.0 & 15) as u32) << 16)
            | (((vis.0 & 15) as u32) << 11)
            | ((offset_bundles as u32) & 0x7FF)
    }
    #[inline]
    pub const fn ibne_rel(vit: Vi, vis: Vi, offset_bundles: i16) -> u32 {
        0x5200_0000
            | (((vit.0 & 15) as u32) << 16)
            | (((vis.0 & 15) as u32) << 11)
            | ((offset_bundles as u32) & 0x7FF)
    }
}

/// Returned when a fixed-capacity [`VuProgramBuilder`] runs out of instruction slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VuAsmOverflow;

/// Fixed-capacity builder for assembling VU0/VU1 microprograms at compile time or runtime.
pub struct VuProgramBuilder<const MAX: usize> {
    bundles: [VuBundle; MAX],
    len: usize,
}

impl<const MAX: usize> VuProgramBuilder<MAX> {
    pub const fn new() -> Self {
        Self {
            bundles: [VuBundle(0); MAX],
            len: 0,
        }
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn bundles(&self) -> &[VuBundle] {
        &self.bundles[..self.len]
    }

    pub fn push_bundle(&mut self, bundle: VuBundle) -> Result<usize, VuAsmOverflow> {
        if self.len >= MAX {
            return Err(VuAsmOverflow);
        }
        let idx = self.len;
        self.bundles[idx] = bundle;
        self.len += 1;
        Ok(idx)
    }

    pub fn push(&mut self, upper_word: u32, lower_word: u32) -> Result<usize, VuAsmOverflow> {
        self.push_bundle(VuBundle::from_parts(upper_word, lower_word))
    }

    pub fn push_loi(&mut self, upper_word: u32, imm: f32) -> Result<usize, VuAsmOverflow> {
        self.push_bundle(VuBundle::with_i_immediate(upper_word, imm))
    }

    pub fn nop_nop(&mut self) -> Result<usize, VuAsmOverflow> {
        self.push(upper::nop(), lower::nop())
    }

    pub fn nop_e_nop(&mut self) -> Result<usize, VuAsmOverflow> {
        self.push_bundle(VuBundle::from_parts(upper::nop(), lower::nop()).with_e_bit())
    }

    /// Patches a previously emitted relative branch target (`branch_idx` -> `target_idx`).
    pub fn patch_branch(&mut self, branch_idx: usize, target_idx: usize) {
        let rel = (target_idx as i32) - ((branch_idx as i32) + 1);
        let old = self.bundles[branch_idx];
        let masked = (old.lower() & !0x7FF) | ((rel as u32) & 0x7FF);
        self.bundles[branch_idx] = VuBundle::from_parts(old.upper(), masked);
    }

    /// Appends `DMA CNT` + `VIF1 MPG` upload packet(s) transferring all instructions into VU1 Micro Mem.
    /// Automatically chunks programs longer than 256 bundles (`MPG` 8-bit `num` limit).
    pub fn append_mpg_chain(
        &self,
        chain: &mut DmaChainBuilder<'_>,
        dest_addr_8byte: u16,
    ) -> Result<(), DmaError> {
        let nop_u64 = VuBundle::from_parts(upper::nop(), lower::nop()).0;
        // Build a stack view of `u64` instruction words without `unsafe` transmute.
        let mut words = [0u64; MAX];
        for (dst, src) in words[..self.len].iter_mut().zip(&self.bundles[..self.len]) {
            *dst = src.0;
        }
        crate::vu1::append_mpg_upload_chain_padded(
            chain,
            dest_addr_8byte,
            &words[..self.len],
            nop_u64,
        )?;
        Ok(())
    }
}

impl<const MAX: usize> Default for VuProgramBuilder<MAX> {
    fn default() -> Self {
        Self::new()
    }
}
