#![no_std]
#![no_main]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

mod cube_geom;

use core::panic::PanicInfo;

use ps2_dma::chain::DmaChainBuilder;
use ps2_engine::camera::Camera;
use ps2_engine::collision::{Aabb, BvhTree, Ray};
use ps2_engine::ecs::{EntityId, MeshComponent, World};
use ps2_engine::font::{bake_swizzled_font_atlas, FONT_ATLAS_H, FONT_ATLAS_W};
use ps2_engine::ui::{Rect, UiContext};
use ps2_formats::{fnv1a_64, Align16, PixelStorageMode, Qword, Rgba32};
use ps2_gs::render::GsDoubleBuffer;
use ps2_gs::swizzle::log2_pow2;
use ps2_gs::tex_regs::{
    append_vram_upload_chain, encode_clamp, encode_st, ClampMode, Tex0Config, TexFunction,
    VramUploadDesc,
};
use ps2_gs::vram::VramAllocator;
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_frame, encode_scissor, encode_xyoffset, encode_xyz2, encode_zbuf,
    GsPrimConfig, GsPrimType, GsReg, GsTestConfig,
};
use ps2_vu::math::{Mat4, Vec4};
use ps2_vu::trig::{cos_f32, sin_f32};

use crate::cube_geom::{face_normal_vec4, generate_tech_tile, CUBE_FACES, CUBE_TEX_SIZE, QUAD_UVS};

const SCREEN_W: f32 = 640.0;
const SCREEN_H: f32 = 448.0;
const GS_ORIGIN_X: f32 = 2048.0 - (SCREEN_W * 0.5);
const GS_ORIGIN_Y: f32 = 2048.0 - (SCREEN_H * 0.5);
const Z_SCALE: f32 = 8_388_607.0;
/// ~9600 ticks of EE Timer 0 (BUSCLK/256 = 576 kHz) corresponds to one 16.67 ms NTSC frame.
const FRAME_BUDGET_TICKS: f32 = 9600.0;

static mut FONT_SWIZZLED: Align16<[u8; FONT_ATLAS_W * FONT_ATLAS_H]> =
    Align16::new([0u8; FONT_ATLAS_W * FONT_ATLAS_H]);
static mut FONT_CLUT: Align16<[u32; 256]> = Align16::new([0u32; 256]);
static mut CUBE_SWIZZLED: Align16<[u8; CUBE_TEX_SIZE * CUBE_TEX_SIZE]> =
    Align16::new([0u8; CUBE_TEX_SIZE * CUBE_TEX_SIZE]);
static mut CUBE_CLUT: Align16<[u32; 256]> = Align16::new([0u32; 256]);
static mut DMA_UPLOAD_BUF: Align16<[Qword; 64]> = Align16::new([Qword::ZERO; 64]);
static mut FRAME_PKT: GifPacket<1024> = GifPacket::new();

struct ScreenVert {
    x: u16,
    y: u16,
    z: u32,
    q: f32,
    s: f32,
    t: f32,
}

fn project(mvp: &Mat4, pos: [f32; 3], uv: [f32; 2]) -> Option<ScreenVert> {
    let clip = mvp.mul_vec4(Vec4::point(pos[0], pos[1], pos[2]));
    if clip.w <= 0.2 {
        return None;
    }
    let q = 1.0 / clip.w;
    let sx = (clip.x * q * 0.5 + 0.5) * SCREEN_W;
    let sy = (0.5 - clip.y * q * 0.5) * SCREEN_H;
    let z_norm = (1.0 - (clip.z * q * 0.5 + 0.5)).clamp(0.0, 1.0);
    Some(ScreenVert {
        x: coord_to_gs_fixed4(sx, GS_ORIGIN_X),
        y: coord_to_gs_fixed4(sy, GS_ORIGIN_Y),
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

struct RenderEnv {
    draw_fbp: u16,
    zbp: u16,
    cube_tex0: u64,
    font_tex0: u64,
    cpu_ratio: f32,
    bvh_hit_center: bool,
}

fn render_frame(
    pkt: &mut GifPacket<1024>,
    world: &World<16>,
    cam: &Camera,
    ui: &UiContext,
    env: RenderEnv,
) {
    pkt.clear();
    let ofx = coord_to_gs_fixed4(GS_ORIGIN_X, 0.0);
    let ofy = coord_to_gs_fixed4(GS_ORIGIN_Y, 0.0);

    let _ = pkt.push_ad(GsReg::Frame1, encode_frame(env.draw_fbp, 10, PixelStorageMode::Psmct32, 0));
    let _ = pkt.push_ad(GsReg::Zbuf1, encode_zbuf(env.zbp, PixelStorageMode::Psmz24, false));
    let _ = pkt.push_ad(GsReg::Xyoffset1, encode_xyoffset(ofx, ofy));
    let _ = pkt.push_ad(GsReg::Scissor1, encode_scissor(0, 639, 0, 447));
    let _ = pkt.push_ad(GsReg::Prmodecont, 1);
    let _ = pkt.push_ad(GsReg::Colclamp, 1);
    let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());

    // Clear color + Z-Buffer to 0
    ui.draw_rect(pkt, Rect::new(0.0, 0.0, SCREEN_W, SCREEN_H), world.clear_color);

    // 3D pass: reverse-Z GEQUAL + textured Gouraud triangles
    let z_gequal = GsTestConfig {
        depth_test_enable: true,
        depth_test_method: 2,
        ..GsTestConfig::DEPTH_ALWAYS
    };
    let _ = pkt.push_ad(GsReg::Test1, z_gequal.encode());
    let _ = pkt.push_ad(GsReg::Tex0_1, env.cube_tex0);
    let _ = pkt.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Repeat, ClampMode::Repeat));
    let textured_tri = GsPrimConfig {
        textured: true,
        ..GsPrimConfig::gouraud(GsPrimType::Triangle)
    };
    let _ = pkt.push_ad(GsReg::Prim, textured_tri.encode());

    let vp = cam.view_projection();
    let view = cam.view_matrix();
    let frustum = cam.frustum();

    world.for_each_renderable(|id, pos, radius, mesh| {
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
            let face = CUBE_FACES[f];
            let local_n = face_normal_vec4(face.normal);
            let view_n = mv.mul_vec4(local_n).normalize3();
            if view_n.z > -0.15 {
                let world_n = model.mul_vec4(local_n).normalize3();
                let color = world.lights.shade_gouraud(world_n, mesh.tint);
                if let (Some(v0), Some(v1), Some(v2), Some(v3)) = (
                    project(&mvp, face.verts[0], QUAD_UVS[0]),
                    project(&mvp, face.verts[1], QUAD_UVS[1]),
                    project(&mvp, face.verts[2], QUAD_UVS[2]),
                    project(&mvp, face.verts[3], QUAD_UVS[3]),
                ) {
                    emit_tri(pkt, color, &v0, &v1, &v2);
                    emit_tri(pkt, color, &v0, &v2, &v3);
                }
            }
            f += 1;
        }
    });

    // 2D GS HUD Overlay pass (translucent panels, live EE CPU budget bar, crisp bitmap text)
    ui.begin_overlay(pkt);
    ui.draw_panel(
        pkt,
        Rect::new(20.0, 18.0, 296.0, 74.0),
        Rgba32::new(8, 14, 28, 0x58),
        Rgba32::new(72, 188, 255, 0x80),
    );
    ui.draw_text(
        pkt,
        env.font_tex0,
        [30.0, 28.0],
        1.5,
        Rgba32::new(110, 220, 255, 0x80),
        "RUSTEDPS2 ENGINE V0.1",
    );
    ui.draw_text(
        pkt,
        env.font_tex0,
        [30.0, 48.0],
        1.0,
        Rgba32::new(220, 235, 255, 0x80),
        if env.bvh_hit_center {
            "640X448 60FPS  BVH RAY: HIT"
        } else {
            "640X448 60FPS  BVH RAY: MISS"
        },
    );
    ui.draw_text(
        pkt,
        env.font_tex0,
        [30.0, 66.0],
        1.0,
        Rgba32::new(180, 200, 220, 0x80),
        "EE CPU:",
    );
    let bar_fill = if env.cpu_ratio < 0.6 {
        Rgba32::new(64, 240, 128, 0x80)
    } else {
        Rgba32::new(255, 192, 64, 0x80)
    };
    ui.draw_progress_bar(
        pkt,
        Rect::new(84.0, 65.0, 218.0, 14.0),
        env.cpu_ratio,
        Rgba32::new(20, 28, 44, 0x80),
        bar_fill,
    );

    // Bottom engine status strip
    ui.draw_panel(
        pkt,
        Rect::new(20.0, 398.0, 600.0, 30.0),
        Rgba32::new(8, 14, 28, 0x58),
        Rgba32::new(64, 130, 210, 0x80),
    );
    ui.draw_text(
        pkt,
        env.font_tex0,
        [32.0, 409.0],
        1.0,
        Rgba32::new(210, 228, 255, 0x80),
        "SOA WORLD (3 ENTITIES) + LIGHTRIG + BVH + PSMT8 BITMAP HUD",
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn ps2_main() -> ! {
    let mut vram = VramAllocator::new();
    let fb0 = vram.alloc_framebuffer(640, 448, PixelStorageMode::Psmct32).expect("fb0");
    let fb1 = vram.alloc_framebuffer(640, 448, PixelStorageMode::Psmct32).expect("fb1");
    let zb = vram.alloc_zbuffer(640, 448, PixelStorageMode::Psmz24).expect("zb");
    vram.pin_current_watermark();

    // Page-aligned allocations: 128x64 font (32 blocks = 1 page) -> 64x64 cube (16 blocks) -> CLUTs
    let font_tex = vram
        .alloc_texture(FONT_ATLAS_W as u16, FONT_ATLAS_H as u16, PixelStorageMode::Psmt8)
        .expect("font tex");
    let cube_tex = vram
        .alloc_texture(CUBE_TEX_SIZE as u16, CUBE_TEX_SIZE as u16, PixelStorageMode::Psmt8)
        .expect("cube tex");
    let font_clut = vram.alloc_clut(256, PixelStorageMode::Psmct32).expect("font clut");
    let cube_clut = vram.alloc_clut(256, PixelStorageMode::Psmct32).expect("cube clut");

    let font_tex0 = Tex0Config {
        tbp0: font_tex.tbp,
        tbw: font_tex.tbw,
        psm: PixelStorageMode::Psmt8,
        tw: log2_pow2(FONT_ATLAS_W as u16).expect("pow2"),
        th: log2_pow2(FONT_ATLAS_H as u16).expect("pow2"),
        use_alpha: true, // TCC=1 so alpha cutout discards transparent glyph pixels
        tfx: TexFunction::Modulate,
        cbp: font_clut.tbp,
        cpsm: PixelStorageMode::Psmct32,
        csm2: false,
        csa: 0,
        cld: 1,
    }
    .encode();

    let cube_tex0 = Tex0Config {
        tbp0: cube_tex.tbp,
        tbw: cube_tex.tbw,
        psm: PixelStorageMode::Psmt8,
        tw: log2_pow2(CUBE_TEX_SIZE as u16).expect("pow2"),
        th: log2_pow2(CUBE_TEX_SIZE as u16).expect("pow2"),
        use_alpha: false,
        tfx: TexFunction::Modulate,
        cbp: cube_clut.tbp,
        cpsm: PixelStorageMode::Psmct32,
        csm2: false,
        csa: 0,
        cld: 1,
    }
    .encode();

    let mut world = World::<16>::new();
    world.clear_color = Rgba32::new(10, 16, 30, 0x80);
    let center_cube: EntityId = world
        .spawn(
            Vec4::point(0.0, -0.15, 0.0),
            [0.35, 0.0, 0.0],
            1.15,
            1.8,
            Some(MeshComponent {
                mesh_hash: fnv1a_64("cube_center"),
                tex_hash: fnv1a_64("tile"),
                tint: Rgba32::new(255, 240, 225, 0x80),
                visible: true,
            }),
        )
        .expect("center cube");
    let orbiter_a: EntityId = world
        .spawn(
            Vec4::point(-2.6, 0.4, 0.0),
            [0.2, 0.0, 0.0],
            0.55,
            1.0,
            Some(MeshComponent {
                mesh_hash: fnv1a_64("cube_a"),
                tex_hash: fnv1a_64("tile"),
                tint: Rgba32::new(110, 235, 255, 0x80),
                visible: true,
            }),
        )
        .expect("orbiter a");
    let orbiter_b: EntityId = world
        .spawn(
            Vec4::point(2.6, -0.4, 0.0),
            [-0.2, 0.0, 0.0],
            0.55,
            1.0,
            Some(MeshComponent {
                mesh_hash: fnv1a_64("cube_b"),
                tex_hash: fnv1a_64("tile"),
                tint: Rgba32::new(255, 150, 195, 0x80),
                visible: true,
            }),
        )
        .expect("orbiter b");

    let ui = UiContext::new(SCREEN_W, SCREEN_H);

    #[cfg(target_arch = "mips")]
    {
        use ps2_hal::mmio::to_dma_phys_addr;
        use ps2_hal::timer::{self, TimerClock};

        // DTV 480p (0x50) Progressive: 60Hz crisp non-interlaced pixels for 3D + bitmap HUD
        ps2_hal::gs_priv::hw::init_progressive_640x448();
        ps2_hal::dmac::hw::enable_dmac();
        timer::hw::start_timer0(TimerClock::BusClkDiv256);

        unsafe {
            let f_tex = &mut *core::ptr::addr_of_mut!(FONT_SWIZZLED);
            let f_clut = &mut *core::ptr::addr_of_mut!(FONT_CLUT);
            bake_swizzled_font_atlas(f_tex.get_mut(), f_clut.get_mut());

            let c_tex = &mut *core::ptr::addr_of_mut!(CUBE_SWIZZLED);
            let c_clut = &mut *core::ptr::addr_of_mut!(CUBE_CLUT);
            generate_tech_tile(c_tex, c_clut);

            let upload_buf = (&mut *core::ptr::addr_of_mut!(DMA_UPLOAD_BUF)).get_mut();
            let mut chain = DmaChainBuilder::new(upload_buf);
            // 128x64 PSMT8 swizzled uploads as 64x32 PSMCT32 (512 qwords)
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: font_tex.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: (FONT_ATLAS_W / 2) as u16,
                    height: (FONT_ATLAS_H / 2) as u16,
                    src_phys_addr: to_dma_phys_addr(f_tex.get().as_ptr() as usize),
                    src_qwc: ((FONT_ATLAS_W * FONT_ATLAS_H) / 16) as u16,
                },
            );
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: font_clut.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: 16,
                    height: 16,
                    src_phys_addr: to_dma_phys_addr(f_clut.get().as_ptr() as usize),
                    src_qwc: 64,
                },
            );
            // 64x64 PSMT8 swizzled uploads as 32x32 PSMCT32 (256 qwords)
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: cube_tex.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: (CUBE_TEX_SIZE / 2) as u16,
                    height: (CUBE_TEX_SIZE / 2) as u16,
                    src_phys_addr: to_dma_phys_addr(c_tex.get().as_ptr() as usize),
                    src_qwc: ((CUBE_TEX_SIZE * CUBE_TEX_SIZE) / 16) as u16,
                },
            );
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: cube_clut.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: 16,
                    height: 16,
                    src_phys_addr: to_dma_phys_addr(c_clut.get().as_ptr() as usize),
                    src_qwc: 64,
                },
            );
            if let Ok(final_chain) = chain.finish_end() {
                ps2_dma::sender::hw::send_gif_chain(final_chain);
                ps2_dma::sender::hw::sync_all_graphics_dma();
            }
        }

        let mut db = GsDoubleBuffer::new(fb0.fbp, fb1.fbp, fb0.fbw, PixelStorageMode::Psmct32);
        let mut bvh = BvhTree::<16>::new();
        let mut t: f32 = 0.0;
        let mut last_cpu_ratio: f32 = 0.08;

        loop {
            let t0 = timer::hw::read_timer0();

            world.set_rotation(center_cube, [0.35 + sin_f32(t * 0.7) * 0.25, t, 0.15]);
            world.set_position(
                orbiter_a,
                Vec4::point(cos_f32(t * 1.1) * 2.55, sin_f32(t * 1.6) * 0.65, sin_f32(t * 1.1) * 1.6),
            );
            world.set_rotation(orbiter_a, [t * 1.4, -t * 1.8, 0.0]);

            world.set_position(
                orbiter_b,
                Vec4::point(-cos_f32(t * 1.1) * 2.55, -sin_f32(t * 1.6) * 0.65, -sin_f32(t * 1.1) * 1.6),
            );
            world.set_rotation(orbiter_b, [-t * 1.2, t * 1.5, 0.3]);

            let mut bvh_items = [
                (0u32, world.aabb(center_cube).unwrap_or(Aabb::EMPTY)),
                (1u32, world.aabb(orbiter_a).unwrap_or(Aabb::EMPTY)),
                (2u32, world.aabb(orbiter_b).unwrap_or(Aabb::EMPTY)),
            ];
            bvh.rebuild(&mut bvh_items);

            let cam = Camera::new(
                Vec4::point(sin_f32(t * 0.35) * 0.8, 0.85, 6.2),
                Vec4::point(0.0, -0.1, 0.0),
                SCREEN_W / SCREEN_H,
            );
            let center_ray = Ray::new(cam.position, cam.target.sub3(cam.position));
            let bvh_hit = bvh.raycast(center_ray).is_some();

            unsafe {
                let pkt = &mut *core::ptr::addr_of_mut!(FRAME_PKT);
                render_frame(
                    pkt,
                    &world,
                    &cam,
                    &ui,
                    RenderEnv {
                        draw_fbp: db.draw_fbp(),
                        zbp: zb.fbp,
                        cube_tex0,
                        font_tex0,
                        cpu_ratio: last_cpu_ratio,
                        bvh_hit_center: bvh_hit,
                    },
                );
                ps2_dma::sender::hw::send_gif_normal(pkt.finish_eop());
                ps2_dma::sender::hw::sync_all_graphics_dma();
            }

            let t1 = timer::hw::read_timer0();
            let ticks = timer::hw::elapsed_ticks(t0, t1) as f32;
            last_cpu_ratio = (ticks / FRAME_BUDGET_TICKS).clamp(0.03, 1.0);

            ps2_hal::gs_priv::hw::wait_vsync();
            db.present_and_swap();

            t += 0.022;
            if t > core::f32::consts::TAU * 100.0 {
                t -= core::f32::consts::TAU * 100.0;
            }
        }
    }

    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (fb0, fb1, zb, font_tex0, cube_tex0, center_cube, orbiter_a, orbiter_b, ui, render_frame);
        loop {
            core::hint::spin_loop();
        }
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    loop {
        #[cfg(target_arch = "mips")]
        unsafe {
            core::arch::asm!("nop", "nop", "nop", "nop", "nop", "nop", options(nomem, nostack));
        }
        #[cfg(not(target_arch = "mips"))]
        core::hint::spin_loop();
    }
}
