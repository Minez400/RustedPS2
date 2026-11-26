//! Procedural built-in 3D geometry and resolution-aware GS 3D/2D frame pass emitter.

use ps2_formats::{Align16, PixelStorageMode, Rgba32};
use ps2_gs::swizzle::swizzle_psmt8_to_psmct32;
use ps2_gs::tex_regs::{encode_alpha, encode_clamp, encode_st, AlphaConfig, ClampMode};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_frame, encode_scissor, encode_xyoffset, encode_xyz2, encode_zbuf,
    GsPrimConfig, GsPrimType, GsReg, GsTestConfig,
};
use ps2_vu::math::{Mat4, Vec4};

use crate::camera::Camera;
use crate::clipper::{clip_triangle_near_and_guard, ClipVert};
use crate::ecs::World;
use crate::ui::UiContext;

pub const DEFAULT_CUBE_TEX_SIZE: usize = 64;

/// Returns exact integer maximum Z value representable by the active GS `ZBUF` pixel format.
#[inline]
pub const fn max_z_for_psm(zb_psm: PixelStorageMode) -> f32 {
    match zb_psm {
        PixelStorageMode::Psmz16s => 65_535.0,
        _ => 16_777_215.0,
    }
}

/// Evaluates true perspective view-space front-face test (`view_pos · view_normal < 0`).
#[inline]
pub fn is_face_front_facing(mv: &Mat4, face: &CubeFace) -> bool {
    let local_n = Vec4::dir(face.normal[0], face.normal[1], face.normal[2]);
    let view_n = mv.mul_vec4(local_n).normalize3();
    let view_p = mv.mul_vec4(Vec4::point(face.verts[0][0], face.verts[0][1], face.verts[0][2]));
    view_p.dot3(view_n) < 0.0
}

#[derive(Clone, Copy)]
pub struct CubeFace {
    pub verts: [[f32; 3]; 4],
    pub normal: [f32; 3],
}

pub const QUAD_UVS: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];

pub const CUBE_FACES: [CubeFace; 6] = [
    CubeFace {
        verts: [[-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]],
        normal: [0.0, 0.0, 1.0],
    },
    CubeFace {
        verts: [[1.0, -1.0, -1.0], [-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [1.0, 1.0, -1.0]],
        normal: [0.0, 0.0, -1.0],
    },
    CubeFace {
        verts: [[1.0, -1.0, 1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0]],
        normal: [1.0, 0.0, 0.0],
    },
    CubeFace {
        verts: [[-1.0, -1.0, -1.0], [-1.0, -1.0, 1.0], [-1.0, 1.0, 1.0], [-1.0, 1.0, -1.0]],
        normal: [-1.0, 0.0, 0.0],
    },
    CubeFace {
        verts: [[-1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0]],
        normal: [0.0, 1.0, 0.0],
    },
    CubeFace {
        verts: [[-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, 1.0]],
        normal: [0.0, -1.0, 0.0],
    },
];

/// Generates the built-in 64x64 `PSMT8` swizzled grid texture + 256-entry CLUT.
pub fn generate_default_cube_tile(
    out_swizzled: &mut Align16<[u8; DEFAULT_CUBE_TEX_SIZE * DEFAULT_CUBE_TEX_SIZE]>,
    out_clut: &mut Align16<[u32; 256]>,
) {
    let mut linear = [0u8; DEFAULT_CUBE_TEX_SIZE * DEFAULT_CUBE_TEX_SIZE];
    let mut y = 0;
    while y < DEFAULT_CUBE_TEX_SIZE {
        let mut x = 0;
        while x < DEFAULT_CUBE_TEX_SIZE {
            let border = x < 3
                || y < 3
                || x >= DEFAULT_CUBE_TEX_SIZE - 3
                || y >= DEFAULT_CUBE_TEX_SIZE - 3;
            let checker = ((x / 8) + (y / 8)) & 1;
            linear[y * DEFAULT_CUBE_TEX_SIZE + x] = if border {
                2
            } else if checker == 0 {
                0
            } else {
                1
            };
            x += 1;
        }
        y += 1;
    }
    swizzle_psmt8_to_psmct32(
        &linear,
        out_swizzled.get_mut(),
        DEFAULT_CUBE_TEX_SIZE,
        DEFAULT_CUBE_TEX_SIZE,
    );

    let clut = out_clut.get_mut();
    let mut i = 0;
    while i < 256 {
        clut[i] = 0x80FF_FFFF;
        i += 1;
    }
    clut[0] = 0x80E8_DCD4;
    clut[1] = 0x80B0_6C30;
    clut[2] = 0x8040_B8FF;
}

pub struct FrameTargetDesc {
    pub draw_fbp: u16,
    pub fbw: u8,
    pub fb_psm: PixelStorageMode,
    pub zbp: u16,
    pub zb_psm: PixelStorageMode,
    pub width: u16,
    pub height: u16,
    pub clear_color: Rgba32,
}

/// Emits GS frame setup (`FRAME_1`, `ZBUF_1`, `XYOFFSET_1`, `SCISSOR_1`) and clears framebuffer + Z-Buffer.
pub fn emit_frame_begin<const N: usize>(
    pkt: &mut GifPacket<N>,
    ui: &UiContext,
    target: FrameTargetDesc,
) {
    let w = target.width.max(1);
    let h = target.height.max(1);
    let ofx = coord_to_gs_fixed4(ui.origin_x, 0.0);
    let ofy = coord_to_gs_fixed4(ui.origin_y, 0.0);

    let _ = pkt.push_ad(
        GsReg::Frame1,
        encode_frame(target.draw_fbp, target.fbw, target.fb_psm, 0),
    );
    let _ = pkt.push_ad(GsReg::Zbuf1, encode_zbuf(target.zbp, target.zb_psm, false));
    let _ = pkt.push_ad(GsReg::Xyoffset1, encode_xyoffset(ofx, ofy));
    let _ = pkt.push_ad(GsReg::Scissor1, encode_scissor(0, w - 1, 0, h - 1));
    let _ = pkt.push_ad(GsReg::Prmodecont, 1);
    let _ = pkt.push_ad(GsReg::Colclamp, 1);
    let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
    let _ = pkt.push_ad(GsReg::Prim, GsPrimConfig::flat(GsPrimType::Sprite).encode());
    let _ = pkt.push_ad(GsReg::Rgbaq, target.clear_color.to_gs_rgbaq(1.0));
    let x0 = coord_to_gs_fixed4(0.0, ui.origin_x);
    let y0 = coord_to_gs_fixed4(0.0, ui.origin_y);
    let x1 = coord_to_gs_fixed4(w as f32, ui.origin_x);
    let y1 = coord_to_gs_fixed4(h as f32, ui.origin_y);
    let _ = pkt.push_ad(GsReg::Xyz2, encode_xyz2(x0, y0, 0));
    let _ = pkt.push_ad(GsReg::Xyz2, encode_xyz2(x1, y1, 0));
}

struct ScreenVert {
    x: u16,
    y: u16,
    z: u32,
    q: f32,
    s: f32,
    t: f32,
}

fn clip_to_screen(
    cv: ClipVert,
    screen_w: f32,
    screen_h: f32,
    z_max: f32,
    ui: &UiContext,
) -> ScreenVert {
    let q = 1.0 / cv.clip.w;
    let sx = (cv.clip.x * q * 0.5 + 0.5) * screen_w;
    let sy = (0.5 - cv.clip.y * q * 0.5) * screen_h;
    let z_norm = (1.0 - (cv.clip.z * q * 0.5 + 0.5)).clamp(0.0, 1.0);
    let sz = (z_norm * z_max) as u32;
    ScreenVert {
        x: coord_to_gs_fixed4(sx, ui.origin_x),
        y: coord_to_gs_fixed4(sy, ui.origin_y),
        z: sz.min(z_max as u32),
        q,
        s: cv.uv[0] * q,
        t: cv.uv[1] * q,
    }
}

fn emit_tri<const N: usize>(
    pkt: &mut GifPacket<N>,
    color: Rgba32,
    a: &ScreenVert,
    b: &ScreenVert,
    c: &ScreenVert,
) {
    let verts = [a, b, c];
    let mut i = 0;
    while i < 3 {
        let v = verts[i];
        let _ = pkt.push_ad(GsReg::St, encode_st(v.s, v.t));
        let _ = pkt.push_ad(GsReg::Rgbaq, color.to_gs_rgbaq(v.q));
        let _ = pkt.push_ad(GsReg::Xyz2, encode_xyz2(v.x, v.y, v.z));
        i += 1;
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WorldPassDesc {
    pub screen_w: f32,
    pub screen_h: f32,
    pub default_tex0: u64,
    pub zb_psm: PixelStorageMode,
    pub bilinear: bool,
}

#[inline]
fn setup_3d_gs_state<const N: usize>(pkt: &mut GifPacket<N>, pass: WorldPassDesc) {
    let z_gequal = GsTestConfig {
        depth_test_enable: true,
        depth_test_method: 2,
        ..GsTestConfig::DEPTH_ALWAYS
    };
    // TEX1: LCM=1 (bits 0), MXL=0, MMAG=bilinear[5], MMIN=bilinear[6]
    let filt = u64::from(pass.bilinear);
    let tex1 = 1u64 | (filt << 5) | (filt << 6);
    let dither = u64::from(matches!(pass.zb_psm, PixelStorageMode::Psmz16s));
    let _ = pkt.push_ad(GsReg::Test1, z_gequal.encode());
    let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
    let _ = pkt.push_ad(GsReg::Dthe, dither);
    let _ = pkt.push_ad(GsReg::Tex0_1, pass.default_tex0);
    let _ = pkt.push_ad(GsReg::Tex1_1, tex1);
    let _ = pkt.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Repeat, ClampMode::Repeat));
    let textured_tri = GsPrimConfig {
        textured: true,
        ..GsPrimConfig::gouraud(GsPrimType::Triangle)
    };
    let _ = pkt.push_ad(GsReg::Prim, textured_tri.encode());
}

fn emit_clipped_triangle<const N: usize>(
    pkt: &mut GifPacket<N>,
    color: Rgba32,
    tri: [ClipVert; 3],
    pass: WorldPassDesc,
    z_max: f32,
    ui: &UiContext,
) {
    let mut clipped = [ClipVert::ZERO; 9];
    let n = clip_triangle_near_and_guard(tri, &mut clipped);
    if n < 3 {
        return;
    }
    let anchor = clip_to_screen(clipped[0], pass.screen_w, pass.screen_h, z_max, ui);
    let mut k = 1usize;
    while k + 1 < n {
        let b = clip_to_screen(clipped[k], pass.screen_w, pass.screen_h, z_max, ui);
        let c = clip_to_screen(clipped[k + 1], pass.screen_w, pass.screen_h, z_max, ui);
        emit_tri(pkt, color, &anchor, &b, &c);
        k += 1;
    }
}

/// Renders all visible entities in `world` using camera perspective, frustum culling, and Gouraud lighting.
pub fn render_world_3d<const MAX: usize, const N: usize>(
    pkt: &mut GifPacket<N>,
    world: &World<MAX>,
    cam: &Camera,
    ui: &UiContext,
    pass: WorldPassDesc,
    flush_if_needed: impl FnMut(&mut GifPacket<N>),
) {
    render_world_3d_layer(pkt, world, cam, ui, pass, None, flush_if_needed);
}

/// Renders visible entities in `world` matching `target_layer` (`None` renders all visible layers).
pub fn render_world_3d_layer<const MAX: usize, const N: usize>(
    pkt: &mut GifPacket<N>,
    world: &World<MAX>,
    cam: &Camera,
    ui: &UiContext,
    pass: WorldPassDesc,
    target_layer: Option<u8>,
    mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
) {
    setup_3d_gs_state(pkt, pass);

    let vp = cam.view_projection();
    let view = cam.view_matrix();
    let frustum = cam.frustum();
    let z_max = max_z_for_psm(pass.zb_psm);

    world.for_each_renderable_layered(|id, pos, radius, mesh, layer| {
        if let Some(req) = target_layer {
            if layer != (req & 0x07) {
                return;
            }
        }
        if !frustum.intersects_sphere(pos, radius) {
            return;
        }
        let Some(model) = world.model_matrix(id) else {
            return;
        };
        let mvp = vp.mul_mat4(&model);
        let mv = view.mul_mat4(&model);

        let mut f = 0;
        while f < CUBE_FACES.len() {
            let had_data = !pkt.is_empty();
            flush_if_needed(pkt);
            if had_data && pkt.is_empty() {
                setup_3d_gs_state(pkt, pass);
            }

            let face = CUBE_FACES[f];
            if is_face_front_facing(&mv, &face) {
                let local_n = Vec4::dir(face.normal[0], face.normal[1], face.normal[2]);
                let world_n = model.mul_vec4(local_n).normalize3();
                let color = world.lights.shade_gouraud(world_n, mesh.tint);
                let mut cv = [ClipVert::ZERO; 4];
                let mut v_i = 0;
                while v_i < 4 {
                    let p = face.verts[v_i];
                    cv[v_i] = ClipVert {
                        clip: mvp.mul_vec4(Vec4::point(p[0], p[1], p[2])),
                        uv: QUAD_UVS[v_i],
                    };
                    v_i += 1;
                }
                emit_clipped_triangle(pkt, color, [cv[0], cv[1], cv[2]], pass, z_max, ui);
                emit_clipped_triangle(pkt, color, [cv[0], cv[2], cv[3]], pass, z_max, ui);
            }
            f += 1;
        }
    });
}
