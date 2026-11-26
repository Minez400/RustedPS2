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
use crate::clipper::{clip_triangle_near_and_guard, ClipVert};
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

#[derive(Clone, Copy)]
struct StripVert {
    cv: ClipVert,
    color: Rgba32,
}

impl StripVert {
    const ZERO: Self = Self {
        cv: ClipVert::ZERO,
        color: Rgba32::WHITE,
    };
}

#[inline]
const fn abs_f32(x: f32) -> f32 {
    if x < 0.0 {
        -x
    } else {
        x
    }
}

#[inline]
const fn is_clip_guard_safe(cv: ClipVert) -> bool {
    cv.clip.w >= 0.05
        && (cv.clip.z + cv.clip.w) >= 0.0
        && abs_f32(cv.clip.x) <= 2.5 * cv.clip.w
        && abs_f32(cv.clip.y) <= 2.5 * cv.clip.w
}

#[inline]
const fn average_tri_color(a: Rgba32, b: Rgba32, c: Rgba32) -> Rgba32 {
    Rgba32::new(
        ((a.r as u16 + b.r as u16 + c.r as u16) / 3) as u8,
        ((a.g as u16 + b.g as u16 + c.g as u16) / 3) as u8,
        ((a.b as u16 + b.b as u16 + c.b as u16) / 3) as u8,
        ((a.a as u16 + b.a as u16 + c.a as u16) / 3) as u8,
    )
}

#[inline]
fn emit_strip_vertex<const N: usize>(
    pkt: &mut GifPacket<N>,
    target: &MeshRenderTarget<'_>,
    z_scale: f32,
    sv: StripVert,
    skip_kick: bool,
) {
    let q = 1.0 / sv.cv.clip.w;
    let sx = (sv.cv.clip.x * q * 0.5 + 0.5) * target.screen_w;
    let sy = (0.5 - sv.cv.clip.y * q * 0.5) * target.screen_h;
    let z_norm = (1.0 - (sv.cv.clip.z * q * 0.5 + 0.5)).clamp(0.0, 1.0);
    let _ = pkt.push_ad(GsReg::St, encode_st(sv.cv.uv[0] * q, sv.cv.uv[1] * q));
    let _ = pkt.push_ad(GsReg::Rgbaq, sv.color.to_gs_rgbaq(q));
    let reg = if skip_kick { GsReg::Xyz3 } else { GsReg::Xyz2 };
    let _ = pkt.push_ad(
        reg,
        encode_xyz2(
            coord_to_gs_fixed4(sx, target.ui.origin_x),
            coord_to_gs_fixed4(sy, target.ui.origin_y),
            (z_norm * z_scale) as u32,
        ),
    );
}

#[allow(clippy::too_many_arguments)]
fn emit_mesh_clipped_tri<const N: usize>(
    pkt: &mut GifPacket<N>,
    target: &MeshRenderTarget<'_>,
    z_scale: f32,
    v0: StripVert,
    v1: StripVert,
    v2: StripVert,
    setup_gs: &impl Fn(&mut GifPacket<N>),
    flush_if_needed: &mut impl FnMut(&mut GifPacket<N>),
) {
    let mut clipped = [ClipVert::ZERO; 9];
    let n = clip_triangle_near_and_guard([v0.cv, v1.cv, v2.cv], &mut clipped);
    if n < 3 {
        return;
    }
    let tri_color = average_tri_color(v0.color, v1.color, v2.color);
    let tri_prim = GsPrimConfig {
        textured: true,
        ..GsPrimConfig::gouraud(GsPrimType::Triangle)
    }
    .encode();
    let strip_prim = GsPrimConfig {
        textured: true,
        ..GsPrimConfig::gouraud(GsPrimType::TriangleStrip)
    }
    .encode();

    if pkt.remaining() < 16 {
        flush_if_needed(pkt);
        setup_gs(pkt);
    }
    let _ = pkt.push_ad(GsReg::Prim, tri_prim);

    let anchor = StripVert {
        cv: clipped[0],
        color: tri_color,
    };
    let mut k = 1usize;
    while k + 1 < n {
        if pkt.remaining() < 16 {
            flush_if_needed(pkt);
            setup_gs(pkt);
            let _ = pkt.push_ad(GsReg::Prim, tri_prim);
        }
        let b = StripVert {
            cv: clipped[k],
            color: tri_color,
        };
        let c = StripVert {
            cv: clipped[k + 1],
            color: tri_color,
        };
        emit_strip_vertex(pkt, target, z_scale, anchor, false);
        emit_strip_vertex(pkt, target, z_scale, b, false);
        emit_strip_vertex(pkt, target, z_scale, c, false);
        k += 1;
    }

    if pkt.remaining() < 4 {
        flush_if_needed(pkt);
        setup_gs(pkt);
    } else {
        let _ = pkt.push_ad(GsReg::Prim, strip_prim);
    }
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
        let mut hw_streak: u8 = 0;
        let mut prev2 = StripVert::ZERO;
        let mut prev1 = StripVert::ZERO;

        for v_i in 0..(chunk.vertex_count as usize) {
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
            let local_n = Vec4::dir(
                (pv.normal[0] as f32) / 127.0,
                (pv.normal[1] as f32) / 127.0,
                (pv.normal[2] as f32) / 127.0,
            );
            let world_n = target.model.mul_vec4(local_n).normalize3();
            let color = target.lights.shade_gouraud(world_n, target.tint);
            let cur = StripVert {
                cv: ClipVert {
                    clip,
                    uv: [(pv.uv[0] as f32) / 4096.0, (pv.uv[1] as f32) / 4096.0],
                },
                color,
            };

            if pv.is_adc_skip() || valid_streak < 2 {
                if is_clip_guard_safe(cur.cv) {
                    if pkt.remaining() < 16 {
                        flush_if_needed(pkt);
                        setup_gs(pkt);
                        hw_streak = 0;
                    }
                    emit_strip_vertex(pkt, target, z_scale, cur, true);
                    hw_streak = (hw_streak + 1).min(2);
                } else {
                    hw_streak = 0;
                }
            } else if is_clip_guard_safe(prev2.cv)
                && is_clip_guard_safe(prev1.cv)
                && is_clip_guard_safe(cur.cv)
            {
                if pkt.remaining() < 20 {
                    flush_if_needed(pkt);
                    setup_gs(pkt);
                    hw_streak = 0;
                }
                if hw_streak < 2 {
                    emit_strip_vertex(pkt, target, z_scale, prev2, true);
                    emit_strip_vertex(pkt, target, z_scale, prev1, true);
                    hw_streak = 2;
                }
                emit_strip_vertex(pkt, target, z_scale, cur, false);
            } else {
                emit_mesh_clipped_tri(
                    pkt,
                    target,
                    z_scale,
                    prev2,
                    prev1,
                    cur,
                    &setup_gs,
                    &mut flush_if_needed,
                );
                hw_streak = 0;
            }

            prev2 = prev1;
            prev1 = cur;
            valid_streak = (valid_streak + 1).min(2);
        }
    }
    Ok(())
}
