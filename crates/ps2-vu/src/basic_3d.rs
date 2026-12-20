//! VU1 double-buffered `VIF1 UNPACK` batch builder for `.ps2mesh` (`Ps2VertexPacked`).

use ps2_dma::chain::{DmaChainBuilder, DmaError};
use ps2_dma::vif::{UnpackFormat, VifCode};
use ps2_formats::{Ps2VertexPacked, Qword};

use crate::math::Mat4;
use crate::vu1::Vu1DoubleBufferLayout;

/// Constants reserved at `[0..8)` in VU1 Data Memory (`MVP[4] + Params[1] + LightDir[1] + LightCol[1] + Ambient[1]`).
pub const VU1_CONSTANTS_QWORDS: u16 = 8;

/// Uniform lighting + quantization parameters uploaded once per draw batch.
#[derive(Clone, Copy, Debug)]
pub struct Vu1BatchConstants {
    pub mvp: Mat4,
    pub pos_scale: f32,
    pub light_dir: [f32; 4],
    pub light_col: [f32; 4],
    pub ambient: [f32; 4],
}

/// Computes exact VU1 double-buffer partitioning and emits `VIF1` `BASE`/`OFFSET`/`UNPACK` chains.
pub struct Vu1Basic3dBatcher {
    pub layout: Vu1DoubleBufferLayout,
}

impl Vu1Basic3dBatcher {
    pub const fn new() -> Self {
        let layout = match Vu1DoubleBufferLayout::compute(VU1_CONSTANTS_QWORDS, 4, 2) {
            Some(l) => l,
            None => unreachable!(),
        };
        Self { layout }
    }

    /// Builds a Source-Chain DMA packet uploading VU1 constants (`Vu1BatchConstants`),
    /// packed vertex chunk via `VIF1`, and kicking VU1 (`MSCAL(0)`).
    pub fn build_vif1_batch_chain_with_constants<'a>(
        &self,
        qwords: &'a mut [Qword],
        consts: &Vu1BatchConstants,
        verts: &[Ps2VertexPacked],
    ) -> Result<(&'a [Qword], usize), DmaError> {
        let count = verts
            .len()
            .min(self.layout.max_vertices_per_batch as usize)
            .min(u8::MAX as usize);
        let len = {
            let mut chain = DmaChainBuilder::new(&mut *qwords);
            chain.begin_cnt()?;
            chain.push_vif_quad(
                VifCode::flushe(),
                VifCode::base(self.layout.base),
                VifCode::offset(self.layout.offset),
                VifCode::stcycl(4, 4),
            )?;

            // Upload all 8 constant qwords at VU1 Data Memory [0..8)
            chain.push_vif_quad(
                VifCode::nop(),
                VifCode::nop(),
                VifCode::nop(),
                VifCode::unpack(
                    UnpackFormat::V4_32,
                    VU1_CONSTANTS_QWORDS as u8,
                    0,
                    false,
                    false,
                    false,
                ),
            )?;
            for col in &consts.mvp.cols {
                chain.push_qword(qword_f32([col.x, col.y, col.z, col.w]))?;
            }
            chain.push_qword(Qword::from_u32_quad(
                consts.pos_scale.to_bits(),
                count as u32,
                0,
                0,
            ))?;
            chain.push_qword(qword_f32(consts.light_dir))?;
            chain.push_qword(qword_f32(consts.light_col))?;
            chain.push_qword(qword_f32(consts.ambient))?;

            // Upload quantized vertices TOPS-relative (`V4_32` raw 16B packed quadwords) with ITOP + MSCAL(0)
            if count > 0 {
                chain.push_vif_quad(
                    VifCode::nop(),
                    VifCode::nop(),
                    VifCode::itop(count as u16),
                    VifCode::unpack(UnpackFormat::V4_32, count as u8, 0, false, true, false),
                )?;
                for v in &verts[..count] {
                    let raw = v.to_le_bytes();
                    let lo = u64::from_le_bytes([
                        raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
                    ]);
                    let hi = u64::from_le_bytes([
                        raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
                    ]);
                    chain.push_qword(Qword::from_u64_pair(lo, hi))?;
                }
                chain.push_vif_quad(
                    VifCode::nop(),
                    VifCode::nop(),
                    VifCode::nop(),
                    VifCode::mscal(0),
                )?;
            }
            chain.end_cnt()?;
            chain.finish_end()?;
            chain.qword_len()
        };
        Ok((&qwords[..len], count))
    }

    /// Builds a Source-Chain DMA packet uploading VU1 constants, packed vertex chunk via `VIF1`, and `MSCAL(0)`.
    pub fn build_vif1_batch_chain<'a>(
        &self,
        qwords: &'a mut [Qword],
        mvp: &Mat4,
        pos_scale: f32,
        light_dir: [f32; 4],
        light_col: [f32; 4],
        verts: &[Ps2VertexPacked],
    ) -> Result<&'a [Qword], DmaError> {
        let consts = Vu1BatchConstants {
            mvp: *mvp,
            pos_scale,
            light_dir,
            light_col,
            ambient: [0.2, 0.2, 0.2, 1.0],
        };
        self.build_vif1_batch_chain_with_constants(qwords, &consts, verts)
            .map(|(slice, _)| slice)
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

impl Default for Vu1Basic3dBatcher {
    fn default() -> Self {
        Self::new()
    }
}
