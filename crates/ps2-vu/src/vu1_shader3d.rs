//! Real hardware VU1 3D Lit Microprogram + Double-Buffered `VIF1` Batch Submitter.
//!
//! Static VU1 Data Memory layout (`[0..12)`):
//! - `[0..4)`: MVP Matrix columns (`VF01..VF04`)
//! - `[4]`: ScreenScale (`[half_w, -half_h, -0.5 * z_max, 0.0]`, `VF05` — reversed-Z `GEQUAL`)
//! - `[5]`: ScreenOffset (`[2048.0, 2048.0, 0.5 * z_max, 0.0]`, `VF06`)
//! - `[6]`: Ambient color (`[ar, ag, ab, 1.0]`, `VF07`)
//! - `[7]`: Light 0 direction (`VF08`), `[8]`: Light 0 color (`VF09`)
//! - `[9]`: Light 1 direction (`VF10`), `[10]`: Light 1 color (`VF11`)
//!
//! Double-buffered per-batch `TOPS` (`VI04`) layout:
//! - `0(VI04)`: GS `GIFtag` template (1 QW, patched with `NLOOP | 0x8000` before `XGKICK`)
//! - `1 + k*3 .. 1 + k*3 + 3`: Vertex `k` (`Pos`, `Normal`, `StColor` in 3 QWs)
//! - Output starting at `193(VI04)` (`VI05`): GS `GIFtag` + 3 QWs/vert (`STQ`, `RGBAQ`, `XYZ2`).

use ps2_dma::chain::{DmaChainBuilder, DmaError};
use ps2_dma::vif::{UnpackFormat, VifCode};
use ps2_formats::Qword;

use crate::math::{Mat4, Vec4};
use crate::vu1::Vu1DoubleBufferLayout;
use crate::vu1_asm::{lower, upper, Dest, Field, Vf, Vi, VuBundle, VuProgramBuilder};

pub const VU1_SHADER3D_CONST_QWORDS: u16 = 12;
pub const VU1_SHADER3D_MAX_VERTS: usize = 64;
pub const VU1_SHADER3D_OUT_OFFSET: u16 = 1 + (VU1_SHADER3D_MAX_VERTS as u16) * 3; // 193 QWs

#[derive(Clone, Copy, Debug)]
pub struct Vu1LitConstants {
    pub mvp: Mat4,
    pub screen_scale: [f32; 4],
    pub screen_offset: [f32; 4],
    pub ambient: [f32; 4],
    pub light0_dir: [f32; 4],
    pub light0_col: [f32; 4],
    pub light1_dir: [f32; 4],
    pub light1_col: [f32; 4],
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug)]
pub struct Vu1LitVertex {
    pub pos: Vec4,
    pub normal: Vec4,
    pub st_and_color: [f32; 4], // [s, t, vertex_luma, adc_flag_nonzero]
}

impl Vu1LitVertex {
    #[inline]
    pub const fn new(pos: Vec4, normal: Vec4, s: f32, t: f32, color: [f32; 4]) -> Self {
        Self {
            pos,
            normal,
            st_and_color: [s, t, color[0], 0.0],
        }
    }
}

/// Builds our verified VU1 3D Lit Microprogram (`XTOP`/`XITOP` -> `MVP` -> `DIV` -> 2-Light -> `CLIPw` -> `XGKICK`).
/// Respects VU1's 4-cycle FMAC RAW pipeline latency and populates `STQ.z = Q` for GS packed `STQ`.
pub fn build_lit_3d_vu1_program() -> VuProgramBuilder<128> {
    let mut p = VuProgramBuilder::<128>::new();
    let v_zero = Vf(0);
    let m0 = Vf(1);
    let m1 = Vf(2);
    let m2 = Vf(3);
    let m3 = Vf(4);
    let s_scale = Vf(5);
    let s_off = Vf(6);
    let c_amb = Vf(7);
    let l0_dir = Vf(8);
    let l0_col = Vf(9);
    let l1_dir = Vf(10);
    let l1_col = Vf(11);

    let v_pos = Vf(12);
    let v_nrm = Vf(13);
    let v_stc = Vf(14);
    let v_clip = Vf(15);
    let v_ndc = Vf(16);
    let v_stq = Vf(17);
    let v_lit = Vf(18);
    let v_dot0 = Vf(19);
    let v_tmp = Vf(20);
    let c_scale128 = Vf(21);
    let v_dot1 = Vf(22);
    let v_tmp1 = Vf(23);

    let vi_in = Vi(4);
    let vi_out_tag = Vi(5);
    let vi_out = Vi(6);
    let vi_count = Vi(7);
    let vi_tagw = Vi(1);

    #[inline]
    fn emit(p: &mut VuProgramBuilder<128>, u: u32, l: u32) {
        p.push(u, l).expect("vu1 lit program capacity");
    }

    // Load uniform state `[0..11)` from static VU1 Data Memory and hoist invariant constants:
    // `v_tmp.x = 1.0` (clamp ceiling) and `c_scale128 = 128.0` (RGB/A GS scale).
    emit(&mut p, upper::nop(), lower::lq(Dest::XYZW, m0, 0, Vi(0)));
    emit(&mut p, upper::nop(), lower::lq(Dest::XYZW, m1, 1, Vi(0)));
    emit(&mut p, upper::nop(), lower::lq(Dest::XYZW, m2, 2, Vi(0)));
    emit(&mut p, upper::nop(), lower::lq(Dest::XYZW, m3, 3, Vi(0)));
    emit(&mut p, upper::nop(), lower::lq(Dest::XYZW, s_scale, 4, Vi(0)));
    emit(&mut p, upper::nop(), lower::lq(Dest::XYZW, s_off, 5, Vi(0)));
    emit(&mut p, upper::nop(), lower::lq(Dest::XYZW, c_amb, 6, Vi(0)));
    emit(&mut p, upper::maxw(Dest::X, v_tmp, v_zero, v_zero), lower::lq(Dest::XYZW, l0_dir, 7, Vi(0)));
    emit(&mut p, upper::nop(), lower::lq(Dest::XYZW, l0_col, 8, Vi(0)));
    emit(&mut p, upper::nop(), lower::lq(Dest::XYZW, l1_dir, 9, Vi(0)));
    p.push_loi(upper::nop(), 128.0).expect("vu1 lit program capacity");
    emit(&mut p, upper::addi(Dest::XYZW, c_scale128, v_zero), lower::lq(Dest::XYZW, l1_col, 10, Vi(0)));

    let restart_idx = p.len();
    emit(&mut p, upper::nop(), lower::xtop(vi_in));
    emit(&mut p, upper::nop(), lower::xitop(vi_count));
    // Guard against `ITOP == 0`: skip the loop and `XGKICK` cleanly so `isubiu` never underflows `VI07` to 0xFFFF.
    let zero_guard_idx = p.push(upper::nop(), lower::ibeq_rel(vi_count, Vi(0), 0)).expect("vu1 zero guard");
    emit(&mut p, upper::nop(), lower::lq(Dest::XYZW, v_tmp, 0, vi_in));
    emit(&mut p, upper::nop(), lower::iaddiu(vi_out_tag, vi_in, VU1_SHADER3D_OUT_OFFSET));
    // NLOOP = vertex_count; EOP = 1 encoded as (vi_count + 0x7FFF + 1) -> sets bit 15
    emit(&mut p, upper::nop(), lower::iaddiu(vi_tagw, vi_count, 0x7FFF));
    emit(&mut p, upper::nop(), lower::iaddiu(vi_tagw, vi_tagw, 1));
    emit(&mut p, upper::nop(), lower::sq(Dest::XYZW, v_tmp, 0, vi_out_tag));
    // Restore `v_tmp.x = 1.0` after reusing `v_tmp` to copy the GIFtag header QW.
    emit(&mut p, upper::maxw(Dest::X, v_tmp, v_zero, v_zero), lower::isw(Dest::X, vi_tagw, 0, vi_out_tag));
    emit(&mut p, upper::nop(), lower::iaddiu(vi_out, vi_out_tag, 1));
    emit(&mut p, upper::nop(), lower::iaddiu(vi_in, vi_in, 1));
    emit(&mut p, upper::nop(), lower::fcset(0));

    // Compacted VLIW vertex loop (47 cycles/vert vs 55; strictly respects 4-cycle FMAC, 4-cycle CLIPw,
    // and 7-cycle FDIV latencies with zero same-bundle register write conflicts).
    let loop_idx = p.len();
    // 0..2: Load normal first so lighting starts 5 cycles earlier, overlapping MVP multiply-accumulate.
    emit(&mut p, upper::nop(), lower::lq(Dest::XYZW, v_nrm, 1, vi_in));
    emit(&mut p, upper::nop(), lower::lq(Dest::XYZW, v_pos, 0, vi_in));
    emit(&mut p, upper::mul(Dest::XYZ, v_dot0, v_nrm, l0_dir), lower::lq(Dest::XYZW, v_stc, 2, vi_in));
    emit(&mut p, upper::mul(Dest::XYZ, v_dot1, v_nrm, l1_dir), lower::iaddiu(vi_in, vi_in, 3));
    // 4..9: Interleave MVP (uses ACC) with light dot Y-reductions (ready at cycles 6 & 7).
    emit(&mut p, upper::mulax(Dest::XYZW, m0, v_pos), lower::isubiu(vi_count, vi_count, 1));
    emit(&mut p, upper::madday(Dest::XYZW, m1, v_pos), lower::nop());
    emit(&mut p, upper::addy(Dest::X, v_dot0, v_dot0, v_dot0), lower::nop());
    emit(&mut p, upper::addy(Dest::X, v_dot1, v_dot1, v_dot1), lower::nop());
    emit(&mut p, upper::maddaz(Dest::XYZW, m2, v_pos), lower::nop());
    emit(&mut p, upper::maddw(Dest::XYZW, v_clip, m3, v_pos), lower::nop());
    // 10..15: Light dot Z-reductions (ready @ 10/11), `v_lit.w = 1.0`, `v_tmp.w = max(v_clip.w, 0.0)`, `DIV 1/w`.
    emit(&mut p, upper::addz(Dest::X, v_dot0, v_dot0, v_dot0), lower::nop());
    emit(&mut p, upper::addz(Dest::X, v_dot1, v_dot1, v_dot1), lower::nop());
    emit(&mut p, upper::max(Dest::W, v_lit, v_zero, v_zero), lower::nop());
    emit(&mut p, upper::maxx(Dest::W, v_tmp, v_clip, v_zero), lower::div(v_zero, Field::W, v_clip, Field::W));
    emit(&mut p, upper::maxx(Dest::X, v_dot0, v_dot0, v_zero), lower::nop());
    emit(&mut p, upper::maxx(Dest::X, v_dot1, v_dot1, v_zero), lower::nop());
    // 16..21: `CLIPw` (v_tmp.w ready @ 17), light color scales (v_dot0/1 ready @ 18/19), `WAITQ`, `MULQ`, `FCAND`.
    emit(&mut p, upper::nop(), lower::nop());
    emit(&mut p, upper::clipw(v_clip, v_tmp), lower::nop());
    emit(&mut p, upper::mulx(Dest::XYZ, v_lit, l0_col, v_dot0), lower::nop());
    emit(&mut p, upper::mulx(Dest::XYZ, v_tmp1, l1_col, v_dot1), lower::waitq());
    emit(&mut p, upper::mulq(Dest::XYZ, v_ndc, v_clip), lower::nop());
    emit(&mut p, upper::mulq(Dest::XY, v_stq, v_stc), lower::fcand(0x3_FFFF));
    // 22..28: Ambient+L0, ADC bit (`vi_tagw`), STQ.z = Q, viewport scale/offset, MFIR.w ADC into `v_ndc.w`, store STQ.
    emit(&mut p, upper::add(Dest::XYZ, v_lit, v_lit, c_amb), lower::iaddiu(vi_tagw, vi_tagw, 0x7FFF));
    emit(&mut p, upper::addq(Dest::Z, v_stq, v_zero), lower::nop());
    emit(&mut p, upper::mul(Dest::XYZ, v_ndc, v_ndc, s_scale), lower::nop());
    emit(&mut p, upper::nop(), lower::mfir(Dest::W, v_ndc, vi_tagw));
    emit(&mut p, upper::add(Dest::XYZ, v_lit, v_lit, v_tmp1), lower::nop());
    emit(&mut p, upper::nop(), lower::sq(Dest::XYZW, v_stq, 0, vi_out));
    emit(&mut p, upper::add(Dest::XYZ, v_ndc, v_ndc, s_off), lower::nop());
    // 29..37: Clamp lit RGB [0, 1], convert XYZ2 fixed-point, advance `vi_out`, store XYZ2.
    emit(&mut p, upper::nop(), lower::nop());
    emit(&mut p, upper::maxx(Dest::XYZ, v_lit, v_lit, v_zero), lower::nop());
    emit(&mut p, upper::nop(), lower::nop());
    emit(&mut p, upper::ftoi4(Dest::XY, v_ndc, v_ndc), lower::nop());
    emit(&mut p, upper::ftoi0(Dest::Z, v_ndc, v_ndc), lower::nop());
    emit(&mut p, upper::minix(Dest::XYZ, v_lit, v_lit, v_tmp), lower::nop());
    emit(&mut p, upper::nop(), lower::nop());
    emit(&mut p, upper::nop(), lower::iaddiu(vi_out, vi_out, 3));
    emit(&mut p, upper::nop(), lower::sq(Dest::XYZW, v_ndc, -1, vi_out));
    // 38..46: Scale RGBA * 128.0 -> FTOI0 -> store RGBAQ in branch delay slot.
    emit(&mut p, upper::mul(Dest::XYZW, v_lit, v_lit, c_scale128), lower::nop());
    emit(&mut p, upper::nop(), lower::nop());
    emit(&mut p, upper::nop(), lower::nop());
    emit(&mut p, upper::nop(), lower::nop());
    emit(&mut p, upper::ftoi0(Dest::XYZW, v_lit, v_lit), lower::nop());
    emit(&mut p, upper::nop(), lower::nop());
    emit(&mut p, upper::nop(), lower::nop());
    let branch_idx = p.push(upper::nop(), lower::ibne_rel(vi_count, Vi(0), 0)).expect("vu1 branch");
    emit(&mut p, upper::nop(), lower::sq(Dest::XYZW, v_lit, -2, vi_out));
    p.patch_branch(branch_idx, loop_idx);

    emit(&mut p, upper::nop(), lower::xgkick(vi_out_tag));
    let e_bit_idx = p
        .push_bundle(VuBundle::from_parts(upper::nop(), lower::nop()).with_e_bit())
        .expect("vu1 e-bit");
    p.patch_branch(zero_guard_idx, e_bit_idx);
    p.nop_nop().expect("vu1 e-bit delay");
    let b_restart = p.push(upper::nop(), lower::b_rel(0)).expect("vu1 restart branch");
    p.nop_nop().expect("vu1 restart delay");
    p.patch_branch(b_restart, restart_idx);

    p
}

pub struct Vu1Shader3dBatcher {
    pub layout: Vu1DoubleBufferLayout,
}

impl Vu1Shader3dBatcher {
    pub const fn new() -> Self {
        // Each vertex uses 3 input QWs + 3 output QWs = 6 QWs per double-buffer slot (+2 header QWs).
        let layout = match Vu1DoubleBufferLayout::compute(VU1_SHADER3D_CONST_QWORDS, 6, 2) {
            Some(l) => l,
            None => unreachable!(),
        };
        Self { layout }
    }

    /// Emits a Source-Chain DMA packet uploading VU1 constants, GIFtag template, and all `verts`
    /// split into double-buffered batches (`MSCAL(0)` for chunk 0, `MSCNT` for chunks 1..N so VU1
    /// overlaps vertex transformation with VIF1 UNPACK without `FLUSHE` stalls).
    pub fn build_draw_chain<'a>(
        &self,
        qwords: &'a mut [Qword],
        consts: &Vu1LitConstants,
        verts: &[Vu1LitVertex],
        gif_tag_template_lo: u64,
    ) -> Result<&'a [Qword], DmaError> {
        let max_per_batch = VU1_SHADER3D_MAX_VERTS
            .min(self.layout.max_vertices_per_batch as usize)
            // Keep chunks divisible by 3 so triangle lists never split mid-triangle.
            .div_euclid(3)
            * 3;
        let max_per_batch = max_per_batch.max(3);
        let len = {
            let mut chain = DmaChainBuilder::new(&mut *qwords);
            chain.begin_cnt()?;
            chain.push_vif_quad(
                VifCode::flushe(),
                VifCode::base(self.layout.base),
                VifCode::offset(self.layout.offset),
                VifCode::stcycl(4, 4),
            )?;

            // Upload 11 constant QWs at [0..11) once for the entire multi-batch submission
            chain.push_vif_quad(
                VifCode::nop(),
                VifCode::nop(),
                VifCode::nop(),
                VifCode::unpack(UnpackFormat::V4_32, 11, 0, false, false, false),
            )?;
            for col in &consts.mvp.cols {
                chain.push_qword(qword_f32([col.x, col.y, col.z, col.w]))?;
            }
            chain.push_qword(qword_f32(consts.screen_scale))?;
            chain.push_qword(qword_f32(consts.screen_offset))?;
            chain.push_qword(qword_f32(consts.ambient))?;
            chain.push_qword(qword_f32(consts.light0_dir))?;
            chain.push_qword(qword_f32(consts.light0_col))?;
            chain.push_qword(qword_f32(consts.light1_dir))?;
            chain.push_qword(qword_f32(consts.light1_col))?;

            let mut offset = 0usize;
            while offset < verts.len() {
                let count = (verts.len() - offset).min(max_per_batch);
                // `ITOP` = vertex count (`XITOP` reads this); TOPS-relative UNPACK alternates double-buffer slots.
                chain.push_vif_quad(
                    VifCode::nop(),
                    VifCode::nop(),
                    VifCode::itop(count as u16),
                    VifCode::unpack(
                        UnpackFormat::V4_32,
                        1 + (count as u8) * 3,
                        0,
                        false,
                        true,
                        false,
                    ),
                )?;
                // 0(VI04): GS GIFtag template (NREG=3, ST=0x02, RGBAQ=0x01, XYZ2=0x05)
                chain.push_qword(Qword::from_u64_pair(
                    gif_tag_template_lo,
                    0x0000_0000_0000_0512,
                ))?;
                for v in &verts[offset..offset + count] {
                    chain.push_qword(v.pos.to_qword())?;
                    chain.push_qword(v.normal.to_qword())?;
                    chain.push_qword(qword_f32(v.st_and_color))?;
                }
                let kick = if offset == 0 {
                    VifCode::mscal(0)
                } else {
                    VifCode::mscnt()
                };
                chain.push_vif_quad(VifCode::nop(), VifCode::nop(), VifCode::nop(), kick)?;
                offset += count;
            }
            chain.end_cnt()?;
            chain.finish_end()?;
            chain.qword_len()
        };
        Ok(&qwords[..len])
    }
}

impl Default for Vu1Shader3dBatcher {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
const fn qword_f32(v: [f32; 4]) -> Qword {
    Qword::from_u32_quad(
        v[0].to_bits(),
        v[1].to_bits(),
        v[2].to_bits(),
        v[3].to_bits(),
    )
}
