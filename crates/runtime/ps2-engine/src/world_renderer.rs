//! Procedural built-in 3D geometry and resolution-aware GS 3D/2D frame pass emitter.

use ps2_formats::{Align16, PixelStorageMode, Rgba32};
use ps2_gs::swizzle::swizzle_psmt8_to_psmct32;
use ps2_gs::tex_regs::{encode_clamp, encode_st, ClampMode};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_frame, encode_scissor, encode_xyoffset, encode_xyz2, encode_zbuf,
    GsPrimConfig, GsPrimType, GsReg, GsTestConfig,
};
use ps2_vu::math::{Mat4, Vec4};

use crate::camera::Camera;
use crate::ecs::World;
use crate::ui::{Rect, UiContext};

pub const DEFAULT_CUBE_TEX_SIZE: usize = 64;
const Z_SCALE: f32 = 8_388_607.0;

#[derive(Clone, Copy)]
pub struct CubeFace {
    pub verts: [[f32; 3]; 4],
    pub normal: [f32; 3],
}

pub const QUAD_UVS: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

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
    ui.draw_rect(pkt, Rect::new(0.0, 0.0, w as f32, h as f32), target.clear_color);
}

struct ScreenVert {
    x: u16,
    y: u16,
    z: u32,
    q: f32,
    s: f32,
    t: f32,
}

fn project_vertex(
    mvp: &Mat4,
    pos: [f32; 3],
    uv: [f32; 2],
    screen_w: f32,
    screen_h: f32,
    ui: &UiContext,
) -> Option<ScreenVert> {
    let clip = mvp.mul_vec4(Vec4::point(pos[0], pos[1], pos[2]));
    if clip.w <= 0.2 {
        return None;
    }
    let q = 1.0 / clip.w;
    let sx = (clip.x * q * 0.5 + 0.5) * screen_w;
    let sy = (0.5 - clip.y * q * 0.5) * screen_h;
    let z_norm = (1.0 - (clip.z * q * 0.5 + 0.5)).clamp(0.0, 1.0);
    Some(ScreenVert {
        x: coord_to_gs_fixed4(sx, ui.origin_x),
        y: coord_to_gs_fixed4(sy, ui.origin_y),
        z: (z_norm * Z_SCALE) as u32,
        q,
        s: uv[0] * q,
        t: uv[1] * q,
    })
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
    let z_gequal = GsTestConfig {
        depth_test_enable: true,
        depth_test_method: 2,
        ..GsTestConfig::DEPTH_ALWAYS
    };
    let _ = pkt.push_ad(GsReg::Test1, z_gequal.encode());
    let _ = pkt.push_ad(GsReg::Tex0_1, pass.default_tex0);
    let _ = pkt.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Repeat, ClampMode::Repeat));
    let textured_tri = GsPrimConfig {
        textured: true,
        ..GsPrimConfig::gouraud(GsPrimType::Triangle)
    };
    let _ = pkt.push_ad(GsReg::Prim, textured_tri.encode());

    let vp = cam.view_projection();
    let view = cam.view_matrix();
    let frustum = cam.frustum();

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
            flush_if_needed(pkt);
            let face = CUBE_FACES[f];
            let local_n = Vec4::dir(face.normal[0], face.normal[1], face.normal[2]);
            let view_n = mv.mul_vec4(local_n).normalize3();
            // view_n.z > 0 means the face normal points AWAY from the camera (+Z in
            // view space when camera looks down -Z) — skip back-facing polygons.
            if view_n.z >= 0.1 {
                let world_n = model.mul_vec4(local_n).normalize3();
                let color = world.lights.shade_gouraud(world_n, mesh.tint);
                if let (Some(v0), Some(v1), Some(v2), Some(v3)) = (
                    project_vertex(&mvp, face.verts[0], QUAD_UVS[0], pass.screen_w, pass.screen_h, ui),
                    project_vertex(&mvp, face.verts[1], QUAD_UVS[1], pass.screen_w, pass.screen_h, ui),
                    project_vertex(&mvp, face.verts[2], QUAD_UVS[2], pass.screen_w, pass.screen_h, ui),
                    project_vertex(&mvp, face.verts[3], QUAD_UVS[3], pass.screen_w, pass.screen_h, ui),
                ) {
                    emit_tri(pkt, color, &v0, &v1, &v2);
                    emit_tri(pkt, color, &v0, &v2, &v3);
                }
            }
            f += 1;
        }
    });
}
