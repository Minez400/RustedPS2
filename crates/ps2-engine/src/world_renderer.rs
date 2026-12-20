//! Procedural built-in 3D geometry and resolution-aware GS 3D/2D frame pass emitter.

use ps2_formats::{Align16, PixelStorageMode, Rgba32};
use ps2_gs::swizzle::swizzle_psmt8_to_psmct32;
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_frame, encode_scissor, encode_texa, encode_xyoffset, encode_xyz2,
    encode_zbuf, GsPrimConfig, GsPrimType, GsReg, GsTestConfig, DIMX_BAYER_4X4,
};
use ps2_vu::math::{Mat4, Vec4};

use crate::camera::Camera;
use crate::ecs::World;
use crate::texture::TextureHandle;
use crate::ui::UiContext;
use crate::world_renderer_pass::{
    emit_shadow_pass, emit_world_entity, sort_back_to_front, sort_by_state, DrawEntityRef,
    PassState,
};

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
    let view_n = mv.transform_normal3(local_n);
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

/// Generates the built-in 64x64 `PSMT8` swizzled grid texture + 256-entry CLUT directly
/// using an 8 KB staging buffer (`[0..4096]` receives swizzled output, `[4096..8192]` used as scratch,
/// avoiding a 4 KB stack array).
pub fn generate_default_cube_tile_into(
    pixel_staging: &mut [u8],
    out_clut: &mut Align16<[u32; 256]>,
) {
    const N: usize = DEFAULT_CUBE_TEX_SIZE * DEFAULT_CUBE_TEX_SIZE;
    let (out_swizzled, linear) = pixel_staging.split_at_mut(N);
    let linear = &mut linear[..N];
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
        linear,
        out_swizzled,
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
    pub dither: bool,
}

/// Emits GS frame setup (`FRAME_1`, `ZBUF_1`, `XYOFFSET_1`, `SCISSOR_1`, `DIMX`, `DTHE`)
/// and clears both framebuffer and Z-Buffer.
pub fn emit_frame_begin<const N: usize>(
    pkt: &mut GifPacket<N>,
    ui: &UiContext,
    target: FrameTargetDesc,
) {
    let w = target.width.max(1);
    let h = target.height.max(1);
    let ofx = coord_to_gs_fixed4(ui.origin_x, 0.0);
    let ofy = coord_to_gs_fixed4(ui.origin_y, 0.0);
    let dither = u64::from(target.dither);

    let _ = pkt.push_ad(
        GsReg::Frame1,
        encode_frame(target.draw_fbp, target.fbw, target.fb_psm, 0),
    );
    let _ = pkt.push_ad(GsReg::Zbuf1, encode_zbuf(target.zbp, target.zb_psm, false));
    let _ = pkt.push_ad(GsReg::Xyoffset1, encode_xyoffset(ofx, ofy));
    let _ = pkt.push_ad(GsReg::Scissor1, encode_scissor(0, w - 1, 0, h - 1));
    let _ = pkt.push_ad(GsReg::Prmodecont, 1);
    let _ = pkt.push_ad(GsReg::Colclamp, 1);
    let _ = pkt.push_ad(GsReg::Texa, encode_texa(0x00, false, 0x80));
    let _ = pkt.push_ad(GsReg::Dimx, DIMX_BAYER_4X4);
    let _ = pkt.push_ad(GsReg::Dthe, dither);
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

/// Per-frame 3D submission & culling counters displayed in [`crate::overlay`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderStats {
    pub draw_calls: u32,
    pub triangles: u32,
    pub entities_culled: u32,
    pub chunks_culled: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct WorldPassDesc {
    pub screen_w: f32,
    pub screen_h: f32,
    pub default_tex0: u64,
    pub zbp: u16,
    pub zb_psm: PixelStorageMode,
    pub bilinear: bool,
}

/// Renders all visible entities in `world` using camera perspective, frustum culling,
/// materials, fog, shadows, and automatic back-to-front transparency sorting.
pub fn render_world_3d<const MAX: usize, const N: usize>(
    pkt: &mut GifPacket<N>,
    world: &World<MAX>,
    cam: &Camera,
    ui: &UiContext,
    pass: WorldPassDesc,
    flush_if_needed: impl FnMut(&mut GifPacket<N>),
) {
    let mut stats = RenderStats::default();
    render_world_3d_ex(
        pkt,
        world,
        cam,
        ui,
        pass,
        None,
        &mut stats,
        |_| pass.default_tex0,
        flush_if_needed,
    );
}

/// Renders visible entities in `world` matching `target_layer` (`None` renders all visible layers).
pub fn render_world_3d_layer<const MAX: usize, const N: usize>(
    pkt: &mut GifPacket<N>,
    world: &World<MAX>,
    cam: &Camera,
    ui: &UiContext,
    pass: WorldPassDesc,
    target_layer: Option<u8>,
    flush_if_needed: impl FnMut(&mut GifPacket<N>),
) {
    let mut stats = RenderStats::default();
    render_world_3d_ex(
        pkt,
        world,
        cam,
        ui,
        pass,
        target_layer,
        &mut stats,
        |_| pass.default_tex0,
        flush_if_needed,
    );
}

/// Full-featured 3D world pass with texture resolution, `autoSort` transparency, shadows, fog, and stats.
#[allow(clippy::too_many_arguments)]
pub fn render_world_3d_ex<const MAX: usize, const N: usize>(
    pkt: &mut GifPacket<N>,
    world: &World<MAX>,
    cam: &Camera,
    ui: &UiContext,
    pass: WorldPassDesc,
    target_layer: Option<u8>,
    stats: &mut RenderStats,
    resolve_tex0: impl Fn(TextureHandle) -> u64,
    mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
) {
    let view = cam.view_matrix();
    let vp = cam.projection_matrix().mul_mat4(&view);
    let frustum = ps2_vu::math::Frustum::from_mvp(&vp);
    let prep_lights = if world.use_light_system {
        world.light_system.prepare()
    } else {
        crate::lights_ext::PreparedLightSystem::EMPTY
    };

    let dummy = DrawEntityRef {
        id: crate::ecs::EntityId {
            index: 0,
            generation: 0,
        },
        dist_sq: 0.0,
        sort_key: 0,
    };
    // Single front-and-back draw order buffer: opaques grow from `0..opaque_len`,
    // translucents grow downward from `trans_start..MAX` (halves EE stack usage).
    let mut draw_list = [dummy; MAX];
    let mut opaque_len = 0usize;
    let mut trans_start = MAX;

    world.for_each_renderable_layered(|id, pos, radius, mesh, layer| {
        if let Some(req) = target_layer {
            if layer != (req & 0x07) {
                return;
            }
        }
        if !frustum.intersects_sphere(pos, radius) {
            stats.entities_culled = stats.entities_culled.saturating_add(1);
            return;
        }
        if opaque_len >= trans_start {
            return;
        }
        let d = pos.sub3(cam.position);
        let sort_key = match world.material(id) {
            crate::material::Material::Solid => 0,
            crate::material::Material::Emissive => 1,
            crate::material::Material::Wireframe => 2,
            crate::material::Material::DefaultTile => 3,
            crate::material::Material::Textured(h) => 4 + (h.index() as u64),
        };
        let entry = DrawEntityRef {
            id,
            dist_sq: d.dot3(d),
            sort_key,
        };
        if world.auto_sort_transparency && mesh.tint.a < 0x80 {
            trans_start -= 1;
            draw_list[trans_start] = entry;
        } else {
            draw_list[opaque_len] = entry;
            opaque_len += 1;
        }
    });

    // Pass 1: Opaque geometry sorted by material/texture (`ZMSK=0`) to minimize GS TEX0 state switches.
    if opaque_len > 1 {
        sort_by_state(&mut draw_list[..opaque_len]);
    }
    let mut cur_state: Option<PassState> = None;
    for entry in &draw_list[..opaque_len] {
        emit_world_entity(
            pkt,
            world,
            &prep_lights,
            cam,
            &view,
            &vp,
            entry.id,
            pass,
            false,
            &mut cur_state,
            ui,
            stats,
            &resolve_tex0,
            &mut flush_if_needed,
        );
    }

    // Pass 2: Planar projected 3D shadows in a single pass (`ZMSK=1`, positive Z-bias)
    if world.shadow_plane.enabled {
        emit_shadow_pass(
            pkt,
            world,
            &vp,
            target_layer,
            pass,
            ui,
            stats,
            &mut flush_if_needed,
        );
    }

    // Pass 3: Back-to-front sorted translucent geometry (`ZMSK=1`, restores `ZMSK=0` on exit)
    if trans_start < MAX {
        sort_back_to_front(&mut draw_list[trans_start..]);
        cur_state = None;
        for entry in &draw_list[trans_start..] {
            emit_world_entity(
                pkt,
                world,
                &prep_lights,
                cam,
                &view,
                &vp,
                entry.id,
                pass,
                true,
                &mut cur_state,
                ui,
                stats,
                &resolve_tex0,
                &mut flush_if_needed,
            );
        }
        if pkt.remaining() < 4 {
            flush_if_needed(pkt);
        }
        let _ = pkt.push_ad(GsReg::Zbuf1, encode_zbuf(pass.zbp, pass.zb_psm, false));
    }
}