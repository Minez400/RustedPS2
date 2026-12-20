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
use crate::world_renderer::{max_z_for_psm, RenderStats};

#[inline]
const fn next_gen(g: u16) -> u16 {
    let n = g.wrapping_add(1);
    if n == 0 { 1 } else { n }
}

/// Generational handle to a registered `.ps2mesh` (rejects unloaded/stale slots).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MeshHandle {
    index: u16,
    generation: u16,
}

impl MeshHandle {
    pub const INVALID: Self = Self {
        index: u16::MAX,
        generation: 0,
    };

    #[inline]
    pub const fn from_raw_parts(index: u16, generation: u16) -> Self {
        Self { index, generation }
    }

    #[inline]
    pub const fn index(self) -> usize {
        self.index as usize
    }

    #[inline]
    pub const fn generation(self) -> u16 {
        self.generation
    }

    #[inline]
    pub const fn is_valid(self) -> bool {
        self.index != u16::MAX && self.generation != 0
    }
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
    /// Cached `(rpak_base_ptr, offset, len)` to avoid re-parsing the `.rpak` index on every draw.
    rpak_span: Option<(usize, usize, usize)>,
    generation: u16,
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
        rpak_span: None,
        generation: 1,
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
        self.register_mesh_with_span(hash, bytes, None)
    }

    /// Registers a `.ps2mesh` with an optional cached `.rpak` byte span `(base_ptr, offset, len)`.
    pub fn register_mesh_with_span(
        &mut self,
        hash: u64,
        bytes: &[u8],
        rpak_span: Option<(usize, usize, usize)>,
    ) -> Result<MeshHandle, MeshError> {
        if let Some(idx) = (0..MAX).find(|&i| self.slots[i].valid && self.slots[i].hash == hash) {
            if self.slots[idx].rpak_span.is_none() {
                self.slots[idx].rpak_span = rpak_span;
            }
            return Ok(MeshHandle::from_raw_parts(
                idx as u16,
                self.slots[idx].generation,
            ));
        }
        let header = Ps2MeshHeader::from_le_bytes(bytes)?;
        let pos_scale = f32::from_bits(header.reserved[0]);
        if !pos_scale.is_finite() || pos_scale <= 0.0 {
            return Err(MeshError::InvalidFormat);
        }
        let chunks_bytes = (header.vu_chunk_count as usize)
            .checked_mul(Ps2VuChunkDesc::SIZE)
            .ok_or(MeshError::InvalidFormat)?;
        let verts_bytes = (header.vertex_count as usize)
            .checked_mul(Ps2VertexPacked::SIZE)
            .ok_or(MeshError::InvalidFormat)?;
        let total = Ps2MeshHeader::SIZE
            .checked_add(chunks_bytes)
            .and_then(|v| v.checked_add(verts_bytes))
            .ok_or(MeshError::InvalidFormat)?;
        if bytes.len() < total {
            return Err(MeshError::InvalidFormat);
        }
        let free = (0..MAX)
            .find(|&i| !self.slots[i].valid)
            .ok_or(MeshError::CacheFull)?;
        let generation = self.slots[free].generation;
        self.slots[free] = MeshSlot {
            hash,
            meta: MeshMetadata {
                pos_scale,
                chunk_count: header.vu_chunk_count,
                vertex_count: header.vertex_count,
            },
            rpak_span,
            generation,
            valid: true,
        };
        Ok(MeshHandle::from_raw_parts(free as u16, generation))
    }

    #[inline]
    pub fn hash_for(&self, handle: MeshHandle) -> Option<u64> {
        let slot = self
            .slots
            .get(handle.index())
            .filter(|s| s.valid && s.generation == handle.generation())?;
        Some(slot.hash)
    }

    #[inline]
    pub fn cached_rpak_span(&self, handle: MeshHandle) -> Option<(usize, usize, usize)> {
        let slot = self
            .slots
            .get(handle.index())
            .filter(|s| s.valid && s.generation == handle.generation())?;
        slot.rpak_span
    }

    #[inline]
    pub fn metadata(&self, handle: MeshHandle) -> Option<MeshMetadata> {
        let slot = self
            .slots
            .get(handle.index())
            .filter(|s| s.valid && s.generation == handle.generation())?;
        Some(slot.meta)
    }

    /// Unloads a single mesh slot and bumps its generation so stale handles are rejected.
    pub fn unload(&mut self, handle: MeshHandle) -> bool {
        let idx = handle.index();
        if let Some(slot) = self
            .slots
            .get_mut(idx)
            .filter(|s| s.valid && s.generation == handle.generation())
        {
            slot.valid = false;
            slot.generation = next_gen(slot.generation);
            true
        } else {
            false
        }
    }

    /// Clears all registered mesh slots (bumping generations).
    pub fn clear(&mut self) {
        let mut i = 0;
        while i < MAX {
            if self.slots[i].valid {
                self.slots[i].valid = false;
                self.slots[i].generation = next_gen(self.slots[i].generation);
            }
            i += 1;
        }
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
        && (cv.clip.w - cv.clip.z) >= 0.0
        && abs_f32(cv.clip.x) <= 1.75 * cv.clip.w
        && abs_f32(cv.clip.y) <= 1.75 * cv.clip.w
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
) -> u32 {
    let mut clipped = [ClipVert::ZERO; 9];
    let n = clip_triangle_near_and_guard([v0.cv, v1.cv, v2.cv], &mut clipped);
    if n < 3 {
        return 0;
    }
    let tri_color = average_tri_color(v0.color, v1.color, v2.color);
    let alpha_blend = target.tint.a < 0x80;
    let tri_prim = GsPrimConfig {
        textured: true,
        alpha_blend,
        ..GsPrimConfig::gouraud(GsPrimType::Triangle)
    }
    .encode();
    let strip_prim = GsPrimConfig {
        textured: true,
        alpha_blend,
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
    let mut emitted = 0u32;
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
        emitted += 1;
        k += 1;
    }

    if pkt.remaining() < 4 {
        flush_if_needed(pkt);
        setup_gs(pkt);
    } else {
        let _ = pkt.push_ad(GsReg::Prim, strip_prim);
    }
    emitted
}

/// Renders a pre-cooked `.ps2mesh` using frustum-culled VU chunks and native GS `TriangleStrip`
/// with `ADC` restart via `XYZ3` (no degenerate triangles).
pub fn emit_ps2mesh<const N: usize>(
    pkt: &mut GifPacket<N>,
    mesh_bytes: &[u8],
    target: &MeshRenderTarget<'_>,
    flush_if_needed: impl FnMut(&mut GifPacket<N>),
) -> Result<(), MeshError> {
    let mut stats = RenderStats::default();
    emit_ps2mesh_with_stats(pkt, mesh_bytes, target, &mut stats, flush_if_needed)
}

/// Renders a pre-cooked `.ps2mesh` while accumulating per-chunk culling & triangle telemetry into `stats`.
pub fn emit_ps2mesh_with_stats<const N: usize>(
    pkt: &mut GifPacket<N>,
    mesh_bytes: &[u8],
    target: &MeshRenderTarget<'_>,
    stats: &mut RenderStats,
    mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
) -> Result<(), MeshError> {
    let header = Ps2MeshHeader::from_le_bytes(mesh_bytes)?;
    let pos_scale = f32::from_bits(header.reserved[0]);
    if !pos_scale.is_finite() || pos_scale <= 0.0 {
        return Err(MeshError::InvalidFormat);
    }
    let chunks_start = Ps2MeshHeader::SIZE;
    let chunks_bytes = (header.vu_chunk_count as usize)
        .checked_mul(Ps2VuChunkDesc::SIZE)
        .ok_or(MeshError::InvalidFormat)?;
    let verts_start = chunks_start
        .checked_add(chunks_bytes)
        .ok_or(MeshError::InvalidFormat)?;
    if verts_start > mesh_bytes.len() {
        return Err(MeshError::InvalidFormat);
    }

    let setup_gs = |p: &mut GifPacket<N>| {
        let z_gequal = GsTestConfig {
            depth_test_enable: true,
            depth_test_method: 2,
            ..GsTestConfig::DEPTH_ALWAYS
        };
        let _ = p.push_ad(GsReg::Test1, z_gequal.encode());
        let _ = p.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
        let _ = p.push_ad(GsReg::Tex0_1, target.tex0);
        let _ = p.push_ad(GsReg::Tex1_1, 0x61); // LCM=1, MMAG=Linear, MMIN=Linear
        let _ = p.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Repeat, ClampMode::Repeat));
        let strip_prim = GsPrimConfig {
            textured: true,
            alpha_blend: target.tint.a < 0x80,
            ..GsPrimConfig::gouraud(GsPrimType::TriangleStrip)
        };
        let _ = p.push_ad(GsReg::Prim, strip_prim.encode());
    };
    if pkt.remaining() < 16 {
        flush_if_needed(pkt);
    }
    setup_gs(pkt);

    let vp = target.cam.view_projection();
    let mvp = vp.mul_mat4(&target.model);
    let frustum = ps2_vu::math::Frustum::from_mvp(&vp);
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
        .max(1e-6);
    let scale_factor = ps2_vu::trig::sqrt_f32(model_scale_sq);
    // Hoist 3x3 cofactor normal matrix ONCE per mesh draw call instead of recomputing per vertex.
    let n_c0 = target.model.cols[1].cross3(target.model.cols[2]);
    let n_c1 = target.model.cols[2].cross3(target.model.cols[0]);
    let n_c2 = target.model.cols[0].cross3(target.model.cols[1]);
    let n_sign = if target.model.cols[0].dot3(n_c0) < 0.0 { -1.0 } else { 1.0 };
    const INV_127: f32 = 1.0 / 127.0;
    const INV_4096: f32 = 1.0 / 4096.0;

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
            chunk.bounding_sphere[3].max(0.05) * scale_factor,
        ) {
            stats.chunks_culled = stats.chunks_culled.saturating_add(1);
            continue;
        }
        stats.draw_calls = stats.draw_calls.saturating_add(1);

        let mut valid_streak: u8 = 0;
        let mut hw_streak: u8 = 0;
        let mut tri_odd = false;
        let mut prev2 = StripVert::ZERO;
        let mut prev1 = StripVert::ZERO;

        for v_i in 0..(chunk.vertex_count as usize) {
            let Some(v_off) = (chunk.vertex_offset as usize)
                .checked_add(v_i)
                .and_then(|idx| idx.checked_mul(Ps2VertexPacked::SIZE))
                .and_then(|bytes| verts_start.checked_add(bytes))
            else {
                break;
            };
            let Some(v_end) = v_off.checked_add(Ps2VertexPacked::SIZE) else {
                break;
            };
            let Some(v_slice) = mesh_bytes.get(v_off..v_end) else {
                break;
            };
            let pv = Ps2VertexPacked::from_le_bytes(v_slice)?;
            let local = Vec4::point(
                (pv.pos[0] as f32) * pos_scale,
                (pv.pos[1] as f32) * pos_scale,
                (pv.pos[2] as f32) * pos_scale,
            );
            let clip = mvp.mul_vec4(local);
            let lx = (pv.normal[0] as f32) * INV_127;
            let ly = (pv.normal[1] as f32) * INV_127;
            let lz = (pv.normal[2] as f32) * INV_127;
            let wx = (n_c0.x * lx + n_c1.x * ly + n_c2.x * lz) * n_sign;
            let wy = (n_c0.y * lx + n_c1.y * ly + n_c2.y * lz) * n_sign;
            let wz = (n_c0.z * lx + n_c1.z * ly + n_c2.z * lz) * n_sign;
            let wlen_sq = wx * wx + wy * wy + wz * wz;
            let world_n = if wlen_sq > 1e-24 && wlen_sq.is_finite() {
                let inv = ps2_vu::trig::rsqrt_f32(wlen_sq);
                Vec4::dir(wx * inv, wy * inv, wz * inv)
            } else {
                Vec4::dir(0.0, 1.0, 0.0)
            };
            let color = target.lights.shade_gouraud(world_n, target.tint);
            let cur = StripVert {
                cv: ClipVert {
                    clip,
                    uv: [(pv.uv[0] as f32) * INV_4096, (pv.uv[1] as f32) * INV_4096],
                },
                color,
            };

            if pv.is_adc_skip() || valid_streak < 2 {
                tri_odd = false;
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
            } else {
                let (w0, w1) = if tri_odd { (prev1, prev2) } else { (prev2, prev1) };
                if is_clip_guard_safe(prev2.cv)
                    && is_clip_guard_safe(prev1.cv)
                    && is_clip_guard_safe(cur.cv)
                {
                    if pkt.remaining() < 20 {
                        flush_if_needed(pkt);
                        setup_gs(pkt);
                        hw_streak = 0;
                    }
                    if hw_streak < 2 {
                        // Always prime the GS TriangleStrip 2-slot vertex FIFO in natural strip order
                        // `(prev2, prev1)` so emitting `cur` leaves `[prev1, cur]` for the next vertex.
                        emit_strip_vertex(pkt, target, z_scale, prev2, true);
                        emit_strip_vertex(pkt, target, z_scale, prev1, true);
                        hw_streak = 2;
                    }
                    emit_strip_vertex(pkt, target, z_scale, cur, false);
                    stats.triangles = stats.triangles.saturating_add(1);
                } else {
                    let clipped_tris = emit_mesh_clipped_tri(
                        pkt,
                        target,
                        z_scale,
                        w0,
                        w1,
                        cur,
                        &setup_gs,
                        &mut flush_if_needed,
                    );
                    stats.triangles = stats.triangles.saturating_add(clipped_tris);
                    hw_streak = 0;
                }
                tri_odd = !tri_odd;
            }

            prev2 = prev1;
            prev1 = cur;
            valid_streak = (valid_streak + 1).min(2);
        }
    }
    Ok(())
}
