//! Zero-allocation `.ps2mesh` parser and GS `TriangleStrip` (`ADC` skip via `XYZ3`/`XYZ2`) renderer.

use ps2_formats::{
    fnv1a_64, FormatError, PixelStorageMode, Ps2MeshHeader, Ps2VertexPacked, Ps2VuChunkDesc,
    Rgba32,
};
use ps2_gs::tex_regs::{encode_alpha, encode_clamp, encode_st, AlphaConfig, ClampMode};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_xyz2, GsPrimConfig, GsPrimType, GsReg, GsTestConfig,
};
use ps2_vu::math::{Mat4, Vec4};

use crate::camera::Camera;
use crate::light::LightRig;
use crate::ui::UiContext;
use crate::world_renderer::max_z_for_psm;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshHandle(pub u16);

impl MeshHandle {
    pub const INVALID: Self = Self(u16::MAX);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeshError {
    NotFound,
    CacheFull,
    InvalidFormat,
}

impl From<FormatError> for MeshError {
    fn from(_: FormatError) -> Self {
        Self::InvalidFormat
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshMetadata {
    pub pos_scale: f32,
    pub chunk_count: u32,
    pub vertex_count: u32,
}

#[derive(Clone, Copy)]
struct MeshSlot {
    hash: u64,
    meta: MeshMetadata,
    valid: bool,
}

impl MeshSlot {
    const EMPTY: Self = Self {
        hash: 0,
        meta: MeshMetadata {
            pos_scale: 1.0,
            chunk_count: 0,
            vertex_count: 0,
        },
        valid: false,
    };
}

/// Tracks up to `MAX` `.ps2mesh` headers validated against mounted `.rpak` storage.
pub struct MeshCache<const MAX: usize = 16> {
    slots: [MeshSlot; MAX],
}

impl<const MAX: usize> MeshCache<MAX> {
    pub const fn new() -> Self {
        Self {
            slots: [MeshSlot::EMPTY; MAX],
        }
    }

    pub fn register_mesh(&mut self, hash: u64, bytes: &[u8]) -> Result<MeshHandle, MeshError> {
        if let Some(idx) = (0..MAX).find(|&i| self.slots[i].valid && self.slots[i].hash == hash) {
            return Ok(MeshHandle(idx as u16));
        }
        let header = Ps2MeshHeader::from_le_bytes(bytes)?;
        let chunks_bytes = (header.vu_chunk_count as usize) * Ps2VuChunkDesc::SIZE;
        let verts_bytes = (header.vertex_count as usize) * Ps2VertexPacked::SIZE;
        if bytes.len() < Ps2MeshHeader::SIZE + chunks_bytes + verts_bytes {
            return Err(MeshError::InvalidFormat);
        }
        let free = (0..MAX)
            .find(|&i| !self.slots[i].valid)
            .ok_or(MeshError::CacheFull)?;
        self.slots[free] = MeshSlot {
            hash,
            meta: MeshMetadata {
                pos_scale: f32::from_bits(header.reserved[0]),
                chunk_count: header.vu_chunk_count,
                vertex_count: header.vertex_count,
            },
            valid: true,
        };
        Ok(MeshHandle(free as u16))
    }

    #[inline]
    pub fn hash_for(&self, handle: MeshHandle) -> Option<u64> {
        let slot = self.slots.get(handle.0 as usize).filter(|s| s.valid)?;
        Some(slot.hash)
    }

    #[inline]
    pub fn metadata(&self, handle: MeshHandle) -> Option<MeshMetadata> {
        let slot = self.slots.get(handle.0 as usize).filter(|s| s.valid)?;
        Some(slot.meta)
    }

    #[inline]
    pub fn register_named(&mut self, name: &str, bytes: &[u8]) -> Result<MeshHandle, MeshError> {
        self.register_mesh(fnv1a_64(name), bytes)
    }
}

impl<const MAX: usize> Default for MeshCache<MAX> {
    fn default() -> Self {
        Self::new()
    }
}

pub struct MeshRenderTarget<'a> {
    pub cam: &'a Camera,
    pub lights: &'a LightRig,
    pub ui: &'a UiContext,
    pub screen_w: f32,
    pub screen_h: f32,
    pub tex0: u64,
    pub zb_psm: PixelStorageMode,
    pub model: Mat4,
    pub tint: Rgba32,
}

/// Renders a pre-cooked `.ps2mesh` using frustum-culled VU chunks and native GS `TriangleStrip`
/// with `ADC` restart via `XYZ3` (no degenerate triangles).
pub fn emit_ps2mesh<const N: usize>(
    pkt: &mut GifPacket<N>,
    mesh_bytes: &[u8],
    target: &MeshRenderTarget<'_>,
    mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
) -> Result<(), MeshError> {
    let header = Ps2MeshHeader::from_le_bytes(mesh_bytes)?;
    let pos_scale = f32::from_bits(header.reserved[0]);
    let chunks_start = Ps2MeshHeader::SIZE;
    let verts_start = chunks_start + (header.vu_chunk_count as usize) * Ps2VuChunkDesc::SIZE;

    let setup_gs = |p: &mut GifPacket<N>| {
        let z_gequal = GsTestConfig {
            depth_test_enable: true,
            depth_test_method: 2,
            ..GsTestConfig::DEPTH_ALWAYS
        };
        let dither = u64::from(matches!(target.zb_psm, PixelStorageMode::Psmz16s));
        let _ = p.push_ad(GsReg::Test1, z_gequal.encode());
        let _ = p.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
        let _ = p.push_ad(GsReg::Dthe, dither);
        let _ = p.push_ad(GsReg::Tex0_1, target.tex0);
        let _ = p.push_ad(GsReg::Tex1_1, 0x61); // LCM=1, MMAG=Linear, MMIN=Linear
        let _ = p.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Repeat, ClampMode::Repeat));
        let strip_prim = GsPrimConfig {
            textured: true,
            ..GsPrimConfig::gouraud(GsPrimType::TriangleStrip)
        };
        let _ = p.push_ad(GsReg::Prim, strip_prim.encode());
    };
    setup_gs(pkt);

    let mvp = target.cam.view_projection().mul_mat4(&target.model);
    let frustum = target.cam.frustum();
    let z_scale = max_z_for_psm(target.zb_psm);
    let model_scale_sq = (target.model.cols[0].x * target.model.cols[0].x
        + target.model.cols[0].y * target.model.cols[0].y
        + target.model.cols[0].z * target.model.cols[0].z)
        .max(
            target.model.cols[1].x * target.model.cols[1].x
                + target.model.cols[1].y * target.model.cols[1].y
                + target.model.cols[1].z * target.model.cols[1].z,
        )
        .max(
            target.model.cols[2].x * target.model.cols[2].x
                + target.model.cols[2].y * target.model.cols[2].y
                + target.model.cols[2].z * target.model.cols[2].z,
        )
        .max(1.0);
    // Conservative bounding scale avoids integer libm dependency in `#![no_std]`
    let scale_factor = if model_scale_sq > 1.0 {
        model_scale_sq
    } else {
        1.0
    };

    for c_idx in 0..(header.vu_chunk_count as usize) {
        let c_off = chunks_start + c_idx * Ps2VuChunkDesc::SIZE;
        let chunk = Ps2VuChunkDesc::from_le_bytes(&mesh_bytes[c_off..c_off + Ps2VuChunkDesc::SIZE])?;
        let center_world = target.model.mul_vec4(Vec4::point(
            chunk.bounding_sphere[0],
            chunk.bounding_sphere[1],
            chunk.bounding_sphere[2],
        ));
        if !frustum.intersects_sphere(
            center_world,
            chunk.bounding_sphere[3].max(1.0) * scale_factor,
        ) {
            continue;
        }

        let mut valid_streak: u8 = 0;
        for v_i in 0..(chunk.vertex_count as usize) {
            if pkt.remaining() < 16 {
                flush_if_needed(pkt);
                setup_gs(pkt);
                valid_streak = 0;
            }
            let v_off = verts_start + ((chunk.vertex_offset as usize) + v_i) * Ps2VertexPacked::SIZE;
            let Some(v_slice) = mesh_bytes.get(v_off..v_off + Ps2VertexPacked::SIZE) else {
                break;
            };
            let pv = Ps2VertexPacked::from_le_bytes(v_slice)?;
            let local = Vec4::point(
                (pv.pos[0] as f32) * pos_scale,
                (pv.pos[1] as f32) * pos_scale,
                (pv.pos[2] as f32) * pos_scale,
            );
            let clip = mvp.mul_vec4(local);
            if clip.w <= 0.2 {
                valid_streak = 0;
                continue;
            }
            let q = 1.0 / clip.w;
            let sx = (clip.x * q * 0.5 + 0.5) * target.screen_w;
            let sy = (0.5 - clip.y * q * 0.5) * target.screen_h;
            let z_norm = (1.0 - (clip.z * q * 0.5 + 0.5)).clamp(0.0, 1.0);

            let local_n = Vec4::dir(
                (pv.normal[0] as f32) / 127.0,
                (pv.normal[1] as f32) / 127.0,
                (pv.normal[2] as f32) / 127.0,
            );
            let world_n = target.model.mul_vec4(local_n).normalize3();
            let color = target.lights.shade_gouraud(world_n, target.tint);

            let u = (pv.uv[0] as f32) / 4096.0;
            let v = (pv.uv[1] as f32) / 4096.0;
            let _ = pkt.push_ad(GsReg::St, encode_st(u * q, v * q));
            let _ = pkt.push_ad(GsReg::Rgbaq, color.to_gs_rgbaq(q));

            let skip_kick = pv.is_adc_skip() || valid_streak < 2;
            let reg = if skip_kick { GsReg::Xyz3 } else { GsReg::Xyz2 };
            let _ = pkt.push_ad(
                reg,
                encode_xyz2(
                    coord_to_gs_fixed4(sx, target.ui.origin_x),
                    coord_to_gs_fixed4(sy, target.ui.origin_y),
                    (z_norm * z_scale) as u32,
                ),
            );
            valid_streak = (valid_streak + 1).min(2);
        }
    }
    Ok(())
}
