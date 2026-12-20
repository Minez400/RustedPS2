//! Modular 3D entity, shadow-plane, wireframe, fog, and back-to-front translucent pass helpers.

use ps2_formats::{PixelStorageMode, Rgba32};
use ps2_gs::tex_regs::{encode_alpha, encode_clamp, encode_st, AlphaConfig, ClampMode};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_fogcol, encode_xyz2, encode_xyzf2, encode_zbuf, GsPrimConfig,
    GsPrimType, GsReg, GsTestConfig,
};
use ps2_vu::math::{Mat4, Vec4};

use crate::camera::Camera;
use crate::clipper::{
    clip_colored_triangle_near_and_guard, clip_triangle_near_and_guard, tri_inside_guard_band,
    ClipVert, ColoredClipVert,
};
use crate::ecs::{EntityId, World};
use crate::lights_ext::PreparedLightSystem;
use crate::material::{patch_tex0_tfx, FogConfig, Material, ShadowMode};
use crate::primitives3d::{for_each_primitive_tri, PrimitiveKind};
use crate::scene_graph::ShadowProjector;
use crate::texture::TextureHandle;
use crate::ui::UiContext;
use crate::world_renderer::{max_z_for_psm, RenderStats, WorldPassDesc, QUAD_UVS};

#[derive(Clone, Copy)]
pub(crate) struct ScreenVert {
    x: u16,
    y: u16,
    z: u32,
    q: f32,
    s: f32,
    t: f32,
    fog: u8,
}

#[derive(Clone, Copy)]
pub(crate) struct DrawEntityRef {
    pub id: EntityId,
    pub dist_sq: f32,
    pub sort_key: u64,
}

/// Precomputed 3x3 cofactor columns for transforming surface normals once per entity instead of per triangle.
#[derive(Clone, Copy)]
struct NormalMat3 {
    c0: Vec4,
    c1: Vec4,
    c2: Vec4,
}

impl NormalMat3 {
    #[inline]
    fn from_mat4(m: &Mat4) -> Self {
        let c0 = m.cols[1].cross3(m.cols[2]);
        let c1 = m.cols[2].cross3(m.cols[0]);
        let c2 = m.cols[0].cross3(m.cols[1]);
        let sign = if m.cols[0].dot3(c0) < 0.0 { -1.0 } else { 1.0 };
        let scale_col = |c: Vec4| Vec4::dir(c.x * sign, c.y * sign, c.z * sign);
        Self {
            c0: scale_col(c0),
            c1: scale_col(c1),
            c2: scale_col(c2),
        }
    }

    #[inline]
    fn mul_unnormalized(&self, n: [f32; 3]) -> Vec4 {
        Vec4::dir(
            self.c0.x * n[0] + self.c1.x * n[1] + self.c2.x * n[2],
            self.c0.y * n[0] + self.c1.y * n[1] + self.c2.y * n[2],
            self.c0.z * n[0] + self.c1.z * n[1] + self.c2.z * n[2],
        )
    }

    #[inline]
    fn mul_unit(&self, n: [f32; 3]) -> Vec4 {
        let raw = self.mul_unnormalized(n);
        let len_sq = raw.dot3(raw);
        if len_sq > 1e-24 && len_sq.is_finite() {
            let inv = ps2_vu::trig::rsqrt_f32(len_sq);
            Vec4::dir(raw.x * inv, raw.y * inv, raw.z * inv)
        } else {
            Vec4::dir(0.0, 1.0, 0.0)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PassState {
    pub textured: bool,
    pub alpha_blend: bool,
    pub subtractive: bool,
    pub fog: bool,
    pub wireframe: bool,
    pub tex0: u64,
}

#[inline]
pub(crate) fn clip_to_screen(
    cv: ClipVert,
    pass: WorldPassDesc,
    z_max: f32,
    z_bias: u32,
    fog: FogConfig,
    ui: &UiContext,
) -> ScreenVert {
    let w = if cv.clip.w > 1e-5 { cv.clip.w } else { 1e-5 };
    let q = 1.0 / w;
    let sx = (cv.clip.x * q * 0.5 + 0.5) * pass.screen_w;
    let sy = (0.5 - cv.clip.y * q * 0.5) * pass.screen_h;
    let z_norm = (1.0 - (cv.clip.z * q * 0.5 + 0.5)).clamp(0.0, 1.0);
    let sz = ((z_norm * z_max) as u32).saturating_add(z_bias).min(z_max as u32);
    ScreenVert {
        x: coord_to_gs_fixed4(sx, ui.origin_x),
        y: coord_to_gs_fixed4(sy, ui.origin_y),
        z: sz,
        q,
        s: cv.uv[0] * q,
        t: cv.uv[1] * q,
        fog: fog.factor_u8(w),
    }
}

#[inline]
fn emit_vert<const N: usize>(pkt: &mut GifPacket<N>, color: Rgba32, v: &ScreenVert, textured: bool, fog: bool) {
    if textured {
        let _ = pkt.push_ad(GsReg::St, encode_st(v.s, v.t));
    }
    let _ = pkt.push_ad(GsReg::Rgbaq, color.to_gs_rgbaq(v.q));
    if fog {
        let _ = pkt.push_ad(GsReg::Xyzf2, encode_xyzf2(v.x, v.y, v.z, v.fog));
    } else {
        let _ = pkt.push_ad(GsReg::Xyz2, encode_xyz2(v.x, v.y, v.z));
    }
}

pub(crate) fn setup_pass_gs<const N: usize>(
    pkt: &mut GifPacket<N>,
    pass: WorldPassDesc,
    st: PassState,
    fog_cfg: FogConfig,
    z_mask_write: bool,
) {
    let z_gequal = GsTestConfig {
        depth_test_enable: true,
        depth_test_method: 2,
        ..GsTestConfig::DEPTH_ALWAYS
    };
    let filt = u64::from(pass.bilinear);
    let tex1 = 1u64 | (filt << 5) | (filt << 6);
    let alpha_cfg = if st.subtractive {
        AlphaConfig::SUBTRACTIVE
    } else {
        AlphaConfig::STANDARD_BLEND
    };
    let _ = pkt.push_ad(GsReg::Zbuf1, encode_zbuf(pass.zbp, pass.zb_psm, z_mask_write));
    let _ = pkt.push_ad(GsReg::Test1, z_gequal.encode());
    let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(alpha_cfg));
    if fog_cfg.enabled {
        let _ = pkt.push_ad(
            GsReg::Fogcol,
            encode_fogcol(fog_cfg.color.r, fog_cfg.color.g, fog_cfg.color.b),
        );
    }
    if st.textured {
        let _ = pkt.push_ad(GsReg::Tex0_1, st.tex0);
        let _ = pkt.push_ad(GsReg::Tex1_1, tex1);
        let _ = pkt.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Repeat, ClampMode::Repeat));
    }
    let prim = if st.wireframe {
        GsPrimConfig {
            alpha_blend: st.alpha_blend,
            fog: st.fog,
            ..GsPrimConfig::flat(GsPrimType::Line)
        }
    } else {
        GsPrimConfig {
            textured: st.textured,
            alpha_blend: st.alpha_blend,
            fog: st.fog,
            ..GsPrimConfig::gouraud(GsPrimType::Triangle)
        }
    };
    let _ = pkt.push_ad(GsReg::Prim, prim.encode());
}

#[allow(clippy::too_many_arguments)]
fn emit_clipped_tri<const N: usize>(
    pkt: &mut GifPacket<N>,
    color: Rgba32,
    tri: [ClipVert; 3],
    pass: WorldPassDesc,
    st: PassState,
    fog_cfg: FogConfig,
    z_mask_write: bool,
    z_bias: u32,
    ui: &UiContext,
    stats: &mut RenderStats,
    flush_if_needed: &mut impl FnMut(&mut GifPacket<N>),
) {
    if tri_inside_guard_band(tri) {
        if pkt.remaining() < 18 {
            let had_data = !pkt.is_empty();
            flush_if_needed(pkt);
            if had_data && pkt.is_empty() {
                setup_pass_gs(pkt, pass, st, fog_cfg, z_mask_write);
            }
        }
        let z_max = max_z_for_psm(pass.zb_psm);
        let a = clip_to_screen(tri[0], pass, z_max, z_bias, fog_cfg, ui);
        let b = clip_to_screen(tri[1], pass, z_max, z_bias, fog_cfg, ui);
        let c = clip_to_screen(tri[2], pass, z_max, z_bias, fog_cfg, ui);
        if st.wireframe {
            for (p0, p1) in [(&a, &b), (&b, &c), (&c, &a)] {
                emit_vert(pkt, color, p0, false, st.fog);
                emit_vert(pkt, color, p1, false, st.fog);
            }
        } else {
            emit_vert(pkt, color, &a, st.textured, st.fog);
            emit_vert(pkt, color, &b, st.textured, st.fog);
            emit_vert(pkt, color, &c, st.textured, st.fog);
        }
        stats.triangles = stats.triangles.saturating_add(1);
        return;
    }
    let mut clipped = [ClipVert::ZERO; 9];
    let n = clip_triangle_near_and_guard(tri, &mut clipped);
    if n < 3 {
        return;
    }
    let z_max = max_z_for_psm(pass.zb_psm);
    let anchor = clip_to_screen(clipped[0], pass, z_max, z_bias, fog_cfg, ui);
    let mut k = 1usize;
    while k + 1 < n {
        if pkt.remaining() < 18 {
            let had_data = !pkt.is_empty();
            flush_if_needed(pkt);
            if had_data && pkt.is_empty() {
                setup_pass_gs(pkt, pass, st, fog_cfg, z_mask_write);
            }
        }
        let b = clip_to_screen(clipped[k], pass, z_max, z_bias, fog_cfg, ui);
        let c = clip_to_screen(clipped[k + 1], pass, z_max, z_bias, fog_cfg, ui);
        if st.wireframe {
            for (p0, p1) in [(&anchor, &b), (&b, &c), (&c, &anchor)] {
                emit_vert(pkt, color, p0, false, st.fog);
                emit_vert(pkt, color, p1, false, st.fog);
            }
        } else {
            emit_vert(pkt, color, &anchor, st.textured, st.fog);
            emit_vert(pkt, color, &b, st.textured, st.fog);
            emit_vert(pkt, color, &c, st.textured, st.fog);
        }
        stats.triangles = stats.triangles.saturating_add(1);
        k += 1;
    }
}

#[inline]
fn rgba_to_f32(c: Rgba32) -> [f32; 4] {
    [c.r as f32, c.g as f32, c.b as f32, c.a as f32]
}

#[inline]
fn f32_to_rgba(c: [f32; 4]) -> Rgba32 {
    Rgba32::new(
        c[0].clamp(0.0, 255.0) as u8,
        c[1].clamp(0.0, 255.0) as u8,
        c[2].clamp(0.0, 255.0) as u8,
        c[3].clamp(0.0, 255.0) as u8,
    )
}

#[allow(clippy::too_many_arguments)]
fn emit_clipped_tri_colored<const N: usize>(
    pkt: &mut GifPacket<N>,
    colors: [Rgba32; 3],
    tri: [ClipVert; 3],
    pass: WorldPassDesc,
    st: PassState,
    fog_cfg: FogConfig,
    z_mask_write: bool,
    z_bias: u32,
    ui: &UiContext,
    stats: &mut RenderStats,
    flush_if_needed: &mut impl FnMut(&mut GifPacket<N>),
) {
    if colors[0] == colors[1] && colors[1] == colors[2] {
        emit_clipped_tri(
            pkt,
            colors[0],
            tri,
            pass,
            st,
            fog_cfg,
            z_mask_write,
            z_bias,
            ui,
            stats,
            flush_if_needed,
        );
        return;
    }
    // Fast path: 95%+ of triangles sit inside the guard band -> skip 7-plane clipping & f32 RGBA conversion.
    if tri_inside_guard_band(tri) {
        if pkt.remaining() < 18 {
            let had_data = !pkt.is_empty();
            flush_if_needed(pkt);
            if had_data && pkt.is_empty() {
                setup_pass_gs(pkt, pass, st, fog_cfg, z_mask_write);
            }
        }
        let z_max = max_z_for_psm(pass.zb_psm);
        let a = clip_to_screen(tri[0], pass, z_max, z_bias, fog_cfg, ui);
        let b = clip_to_screen(tri[1], pass, z_max, z_bias, fog_cfg, ui);
        let c = clip_to_screen(tri[2], pass, z_max, z_bias, fog_cfg, ui);
        emit_vert(pkt, colors[0], &a, st.textured, st.fog);
        emit_vert(pkt, colors[1], &b, st.textured, st.fog);
        emit_vert(pkt, colors[2], &c, st.textured, st.fog);
        stats.triangles = stats.triangles.saturating_add(1);
        return;
    }
    let ctri = [
        ColoredClipVert { clip: tri[0].clip, uv: tri[0].uv, rgba: rgba_to_f32(colors[0]) },
        ColoredClipVert { clip: tri[1].clip, uv: tri[1].uv, rgba: rgba_to_f32(colors[1]) },
        ColoredClipVert { clip: tri[2].clip, uv: tri[2].uv, rgba: rgba_to_f32(colors[2]) },
    ];
    let mut clipped = [ColoredClipVert::ZERO; 9];
    let n = clip_colored_triangle_near_and_guard(ctri, &mut clipped);
    if n < 3 {
        return;
    }
    let z_max = max_z_for_psm(pass.zb_psm);
    let anchor = clip_to_screen(
        ClipVert { clip: clipped[0].clip, uv: clipped[0].uv },
        pass,
        z_max,
        z_bias,
        fog_cfg,
        ui,
    );
    let anchor_col = f32_to_rgba(clipped[0].rgba);
    let mut k = 1usize;
    while k + 1 < n {
        if pkt.remaining() < 18 {
            let had_data = !pkt.is_empty();
            flush_if_needed(pkt);
            if had_data && pkt.is_empty() {
                setup_pass_gs(pkt, pass, st, fog_cfg, z_mask_write);
            }
        }
        let b = clip_to_screen(
            ClipVert { clip: clipped[k].clip, uv: clipped[k].uv },
            pass,
            z_max,
            z_bias,
            fog_cfg,
            ui,
        );
        let c = clip_to_screen(
            ClipVert { clip: clipped[k + 1].clip, uv: clipped[k + 1].uv },
            pass,
            z_max,
            z_bias,
            fog_cfg,
            ui,
        );
        let b_col = f32_to_rgba(clipped[k].rgba);
        let c_col = f32_to_rgba(clipped[k + 1].rgba);
        emit_vert(pkt, anchor_col, &anchor, st.textured, st.fog);
        emit_vert(pkt, b_col, &b, st.textured, st.fog);
        emit_vert(pkt, c_col, &c, st.textured, st.fog);
        stats.triangles = stats.triangles.saturating_add(1);
        k += 1;
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_world_entity<const MAX: usize, const N: usize>(
    pkt: &mut GifPacket<N>,
    world: &World<MAX>,
    prep_lights: &PreparedLightSystem,
    cam: &Camera,
    view: &Mat4,
    vp: &Mat4,
    id: EntityId,
    pass: WorldPassDesc,
    z_mask_write: bool,
    cur_state: &mut Option<PassState>,
    ui: &UiContext,
    stats: &mut RenderStats,
    resolve_tex0: &impl Fn(TextureHandle) -> u64,
    flush_if_needed: &mut impl FnMut(&mut GifPacket<N>),
) {
    let Some(model) = world.model_matrix(id) else {
        return;
    };
    let Some(tint) = world.tint(id) else {
        return;
    };
    let mat = world.material(id);
    let tfx = world.tex_function(id);
    let prim_kind = world.primitive(id);

    let (textured, wireframe, tex0) = match mat {
        Material::Solid | Material::Emissive => (false, false, 0),
        Material::Wireframe => (false, true, 0),
        Material::DefaultTile => (true, false, patch_tex0_tfx(pass.default_tex0, tfx)),
        Material::Textured(h) => (true, false, patch_tex0_tfx(resolve_tex0(h), tfx)),
    };
    let want = PassState {
        textured,
        alpha_blend: tint.a < 0x80,
        subtractive: false,
        fog: world.fog.enabled,
        wireframe,
        tex0,
    };
    if *cur_state != Some(want) {
        if pkt.remaining() < 16 {
            flush_if_needed(pkt);
        }
        setup_pass_gs(pkt, pass, want, world.fog, z_mask_write);
        *cur_state = Some(want);
    }

    let mvp = vp.mul_mat4(&model);
    let mv = view.mul_mat4(&model);
    let mv_nmat = NormalMat3::from_mat4(&mv);
    let model_nmat = NormalMat3::from_mat4(&model);
    let eye = [cam.position.x, cam.position.y, cam.position.z];
    let cull_backface = !matches!(prim_kind, PrimitiveKind::Plane) && !wireframe;
    let unlit = matches!(mat, Material::Emissive | Material::Wireframe);
    let per_vert = world.use_light_system && prep_lights.needs_per_vertex();
    stats.draw_calls = stats.draw_calls.saturating_add(1);

    if matches!(prim_kind, PrimitiveKind::Cube) {
        emit_cube_fast(
            pkt,
            world,
            prep_lights,
            &model,
            &mv,
            &mvp,
            &mv_nmat,
            &model_nmat,
            eye,
            tint,
            cull_backface,
            unlit,
            per_vert,
            pass,
            want,
            z_mask_write,
            ui,
            stats,
            flush_if_needed,
        );
        return;
    }

    for_each_primitive_tri(prim_kind, |verts, normal, uvs| {
        if cull_backface {
            let view_n = mv_nmat.mul_unnormalized(normal);
            let view_p = mv.mul_vec4(Vec4::point(verts[0][0], verts[0][1], verts[0][2]));
            if view_p.dot3(view_n) >= 0.0 {
                return;
            }
        }
        let colors = if unlit {
            [tint, tint, tint]
        } else {
            let world_n = model_nmat.mul_unit(normal);
            if world.use_light_system {
                let n_arr = [world_n.x, world_n.y, world_n.z];
                let dir_diff = prep_lights.eval_directional_diffuse(n_arr);
                if per_vert {
                    let shade = |v: [f32; 3]| {
                        let wp = model.mul_vec4(Vec4::point(v[0], v[1], v[2]));
                        prep_lights.shade_vertex_prelit(dir_diff, [wp.x, wp.y, wp.z], n_arr, eye, tint)
                    };
                    [shade(verts[0]), shade(verts[1]), shade(verts[2])]
                } else {
                    let c = PreparedLightSystem::shade_flat_from_diffuse(dir_diff, tint);
                    [c, c, c]
                }
            } else {
                let c = world.lights.shade_gouraud(world_n, tint);
                [c, c, c]
            }
        };
        let tri = [
            ClipVert {
                clip: mvp.mul_vec4(Vec4::point(verts[0][0], verts[0][1], verts[0][2])),
                uv: uvs[0],
            },
            ClipVert {
                clip: mvp.mul_vec4(Vec4::point(verts[1][0], verts[1][1], verts[1][2])),
                uv: uvs[1],
            },
            ClipVert {
                clip: mvp.mul_vec4(Vec4::point(verts[2][0], verts[2][1], verts[2][2])),
                uv: uvs[2],
            },
        ];
        emit_clipped_tri_colored(
            pkt,
            colors,
            tri,
            pass,
            want,
            world.fog,
            z_mask_write,
            0,
            ui,
            stats,
            flush_if_needed,
        );
    });
}

/// Shared-vertex 8-corner Cube path: transforms 8 corners once (not 36), runs 6 face backface tests
/// (not 12), and shares projected ScreenVerts across each visible quad's 2 triangles.
#[allow(clippy::too_many_arguments)]
fn emit_cube_fast<const MAX: usize, const N: usize>(
    pkt: &mut GifPacket<N>,
    world: &World<MAX>,
    prep_lights: &PreparedLightSystem,
    model: &Mat4,
    mv: &Mat4,
    mvp: &Mat4,
    mv_nmat: &NormalMat3,
    model_nmat: &NormalMat3,
    eye: [f32; 3],
    tint: Rgba32,
    cull_backface: bool,
    unlit: bool,
    per_vert: bool,
    pass: WorldPassDesc,
    st: PassState,
    z_mask_write: bool,
    ui: &UiContext,
    stats: &mut RenderStats,
    flush_if_needed: &mut impl FnMut(&mut GifPacket<N>),
) {
    const CORNERS: [[f32; 3]; 8] = [
        [-1.0, -1.0, 1.0],
        [1.0, -1.0, 1.0],
        [1.0, 1.0, 1.0],
        [-1.0, 1.0, 1.0],
        [-1.0, -1.0, -1.0],
        [1.0, -1.0, -1.0],
        [1.0, 1.0, -1.0],
        [-1.0, 1.0, -1.0],
    ];
    const FACES: [([usize; 4], [f32; 3]); 6] = [
        ([0, 1, 2, 3], [0.0, 0.0, 1.0]),
        ([5, 4, 7, 6], [0.0, 0.0, -1.0]),
        ([1, 5, 6, 2], [1.0, 0.0, 0.0]),
        ([4, 0, 3, 7], [-1.0, 0.0, 0.0]),
        ([3, 2, 6, 7], [0.0, 1.0, 0.0]),
        ([4, 5, 1, 0], [0.0, -1.0, 0.0]),
    ];

    let mut clip_c = [Vec4::ZERO; 8];
    let mut world_c = [[0.0f32; 3]; 8];
    let mut ci = 0;
    while ci < 8 {
        let pt = Vec4::point(CORNERS[ci][0], CORNERS[ci][1], CORNERS[ci][2]);
        clip_c[ci] = mvp.mul_vec4(pt);
        if per_vert && !unlit {
            let wp = model.mul_vec4(pt);
            world_c[ci] = [wp.x, wp.y, wp.z];
        }
        ci += 1;
    }

    let z_max = max_z_for_psm(pass.zb_psm);
    let mut f = 0;
    while f < 6 {
        let (idx, normal) = FACES[f];
        if cull_backface {
            let view_n = mv_nmat.mul_unnormalized(normal);
            let p0 = CORNERS[idx[0]];
            let view_p = mv.mul_vec4(Vec4::point(p0[0], p0[1], p0[2]));
            if view_p.dot3(view_n) >= 0.0 {
                f += 1;
                continue;
            }
        }

        let colors: [Rgba32; 4] = if unlit {
            [tint; 4]
        } else {
            let world_n = model_nmat.mul_unit(normal);
            if world.use_light_system {
                let n_arr = [world_n.x, world_n.y, world_n.z];
                let dir_diff = prep_lights.eval_directional_diffuse(n_arr);
                if per_vert {
                    [
                        prep_lights.shade_vertex_prelit(dir_diff, world_c[idx[0]], n_arr, eye, tint),
                        prep_lights.shade_vertex_prelit(dir_diff, world_c[idx[1]], n_arr, eye, tint),
                        prep_lights.shade_vertex_prelit(dir_diff, world_c[idx[2]], n_arr, eye, tint),
                        prep_lights.shade_vertex_prelit(dir_diff, world_c[idx[3]], n_arr, eye, tint),
                    ]
                } else {
                    [PreparedLightSystem::shade_flat_from_diffuse(dir_diff, tint); 4]
                }
            } else {
                [world.lights.shade_gouraud(world_n, tint); 4]
            }
        };

        let cv = [
            ClipVert { clip: clip_c[idx[0]], uv: QUAD_UVS[0] },
            ClipVert { clip: clip_c[idx[1]], uv: QUAD_UVS[1] },
            ClipVert { clip: clip_c[idx[2]], uv: QUAD_UVS[2] },
            ClipVert { clip: clip_c[idx[3]], uv: QUAD_UVS[3] },
        ];

        // Fast quad path: all 4 corners inside guard band -> project 4 verts ONCE for both triangles!
        if !st.wireframe
            && tri_inside_guard_band([cv[0], cv[1], cv[2]])
            && tri_inside_guard_band([cv[0], cv[2], cv[3]])
        {
            if pkt.remaining() < 24 {
                let had_data = !pkt.is_empty();
                flush_if_needed(pkt);
                if had_data && pkt.is_empty() {
                    setup_pass_gs(pkt, pass, st, world.fog, z_mask_write);
                }
            }
            let s0 = clip_to_screen(cv[0], pass, z_max, 0, world.fog, ui);
            let s1 = clip_to_screen(cv[1], pass, z_max, 0, world.fog, ui);
            let s2 = clip_to_screen(cv[2], pass, z_max, 0, world.fog, ui);
            let s3 = clip_to_screen(cv[3], pass, z_max, 0, world.fog, ui);
            emit_vert(pkt, colors[0], &s0, st.textured, st.fog);
            emit_vert(pkt, colors[1], &s1, st.textured, st.fog);
            emit_vert(pkt, colors[2], &s2, st.textured, st.fog);
            emit_vert(pkt, colors[0], &s0, st.textured, st.fog);
            emit_vert(pkt, colors[2], &s2, st.textured, st.fog);
            emit_vert(pkt, colors[3], &s3, st.textured, st.fog);
            stats.triangles = stats.triangles.saturating_add(2);
        } else {
            emit_clipped_tri_colored(
                pkt,
                [colors[0], colors[1], colors[2]],
                [cv[0], cv[1], cv[2]],
                pass,
                st,
                world.fog,
                z_mask_write,
                0,
                ui,
                stats,
                flush_if_needed,
            );
            emit_clipped_tri_colored(
                pkt,
                [colors[0], colors[2], colors[3]],
                [cv[0], cv[2], cv[3]],
                pass,
                st,
                world.fog,
                z_mask_write,
                0,
                ui,
                stats,
                flush_if_needed,
            );
        }
        f += 1;
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_shadow_pass<const MAX: usize, const N: usize>(
    pkt: &mut GifPacket<N>,
    world: &World<MAX>,
    vp: &Mat4,
    target_layer: Option<u8>,
    pass: WorldPassDesc,
    ui: &UiContext,
    stats: &mut RenderStats,
    flush_if_needed: &mut impl FnMut(&mut GifPacket<N>),
) {
    let cfg = world.shadow_plane;
    if !cfg.enabled {
        return;
    }
    let subtractive = matches!(cfg.mode, ShadowMode::Darken);
    // Avoid hardware fog on subtractive shadows (which would subtract `FOGCOL` and invert hues);
    // attenuate subtractive shadow alpha on CPU by the fog factor instead.
    let st = PassState {
        textured: false,
        alpha_blend: true,
        subtractive,
        fog: world.fog.enabled && !subtractive,
        wireframe: false,
        tex0: 0,
    };
    let z_bias = match pass.zb_psm {
        PixelStorageMode::Psmz16s => 16u32,
        _ => 4_096u32,
    };
    let mut started = false;
    let base_alpha = (cfg.opacity.clamp(0.0, 1.0) * 128.0) as u8;

    world.for_each_renderable_layered(|id, pos, radius, _mesh, layer| {
        if let Some(req) = target_layer {
            if layer != (req & 0x07) {
                return;
            }
        }
        if !world.cast_shadow(id) || pos.y < cfg.ground_y {
            return;
        }
        let mut proj = ShadowProjector::new(
            [pos.x, pos.y, pos.z],
            (radius * 0.65).max(0.15),
            cfg.ground_y,
            cfg.light_dir,
        );
        proj.opacity = cfg.opacity;
        let q = proj.shadow_quad();
        let mut cv = [ClipVert::ZERO; 4];
        let mut avg_w = 0.0f32;
        let mut k = 0;
        while k < 4 {
            cv[k] = ClipVert {
                clip: vp.mul_vec4(q[k]),
                uv: [0.0, 0.0],
            };
            avg_w += cv[k].clip.w.max(0.0);
            k += 1;
        }
        if !started {
            if pkt.remaining() < 16 {
                flush_if_needed(pkt);
            }
            setup_pass_gs(pkt, pass, st, world.fog, true);
            started = true;
        }
        let shadow_col = if subtractive {
            let eff_alpha = if world.fog.enabled {
                let fog_f = u16::from(world.fog.factor_u8(avg_w * 0.25));
                ((u16::from(base_alpha) * fog_f) >> 8) as u8
            } else {
                base_alpha
            };
            Rgba32::new(0xFF, 0xFF, 0xFF, eff_alpha)
        } else {
            Rgba32::new(0, 0, 0, base_alpha)
        };
        stats.draw_calls = stats.draw_calls.saturating_add(1);
        emit_clipped_tri(
            pkt,
            shadow_col,
            [cv[0], cv[1], cv[2]],
            pass,
            st,
            world.fog,
            true,
            z_bias,
            ui,
            stats,
            flush_if_needed,
        );
        emit_clipped_tri(
            pkt,
            shadow_col,
            [cv[0], cv[2], cv[3]],
            pass,
            st,
            world.fog,
            true,
            z_bias,
            ui,
            stats,
            flush_if_needed,
        );
    });
    if started {
        if pkt.remaining() < 4 {
            flush_if_needed(pkt);
        }
        let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
        let _ = pkt.push_ad(GsReg::Zbuf1, encode_zbuf(pass.zbp, pass.zb_psm, false));
    }
}

pub(crate) fn sort_by_state(slice: &mut [DrawEntityRef]) {
    let mut i = 1;
    while i < slice.len() {
        let key = slice[i];
        let mut j = i;
        while j > 0 && slice[j - 1].sort_key > key.sort_key {
            slice[j] = slice[j - 1];
            j -= 1;
        }
        slice[j] = key;
        i += 1;
    }
}

pub(crate) fn sort_back_to_front(slice: &mut [DrawEntityRef]) {
    let mut i = 1;
    while i < slice.len() {
        let key = slice[i];
        let mut j = i;
        while j > 0 && slice[j - 1].dist_sq < key.dist_sq {
            slice[j] = slice[j - 1];
            j -= 1;
        }
        slice[j] = key;
        i += 1;
    }
}
