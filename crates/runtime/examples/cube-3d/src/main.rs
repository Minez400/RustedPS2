#![no_std]
#![no_main]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

mod mesh;

use core::panic::PanicInfo;

use ps2_dma::chain::DmaChainBuilder;
use ps2_formats::{Align16, PixelStorageMode, Qword, Rgba32};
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
use ps2_vu::math::{directional_gouraud_color, Frustum, Mat4, Vec4};

use crate::mesh::{face_normal_vec4, generate_swizzled_checkerboard, CUBE_FACES, QUAD_UVS, TEX_SIZE};

const SCREEN_W: f32 = 640.0;
const SCREEN_H: f32 = 448.0;
const GS_ORIGIN_X: f32 = 2048.0 - (SCREEN_W * 0.5);
const GS_ORIGIN_Y: f32 = 2048.0 - (SCREEN_H * 0.5);
const Z_SCALE: f32 = 8_388_607.0; // 24-bit reverse-Z headroom

/// 16-byte aligned static texture + CLUT storage in EE RAM (DMA REF source, zero stack bloat).
static mut TEXTURE_SWIZZLED: Align16<[u8; TEX_SIZE * TEX_SIZE]> =
    Align16::new([0u8; TEX_SIZE * TEX_SIZE]);
static mut TEXTURE_CLUT: Align16<[u32; 256]> = Align16::new([0u32; 256]);
static mut DMA_UPLOAD_BUF: Align16<[Qword; 32]> = Align16::new([Qword::ZERO; 32]);
static mut LAST_FRAME_TICKS: u16 = 0;

struct ScreenVertex {
    x: u16,
    y: u16,
    z: u32,
    q: f32,
    s: f32,
    t: f32,
}

fn project_vertex(mvp: &Mat4, pos: [f32; 3], uv: [f32; 2]) -> Option<ScreenVertex> {
    let clip = mvp.mul_vec4(Vec4::point(pos[0], pos[1], pos[2]));
    if clip.w <= 0.1 {
        return None;
    }
    let q = 1.0 / clip.w;
    let ndc_x = clip.x * q;
    let ndc_y = clip.y * q;
    let ndc_z = clip.z * q;

    let sx = (ndc_x * 0.5 + 0.5) * SCREEN_W;
    let sy = (0.5 - ndc_y * 0.5) * SCREEN_H;
    // Reverse-Z mapping for GS GEQUAL depth test (near -> larger Z, far -> smaller Z)
    let z_norm = (1.0 - (ndc_z * 0.5 + 0.5)).clamp(0.0, 1.0);
    let sz = (z_norm * Z_SCALE) as u32;

    Some(ScreenVertex {
        x: coord_to_gs_fixed4(sx, GS_ORIGIN_X),
        y: coord_to_gs_fixed4(sy, GS_ORIGIN_Y),
        z: sz,
        q,
        s: uv[0] * q,
        t: uv[1] * q,
    })
}

fn emit_triangle(pkt: &mut GifPacket<256>, color: Rgba32, a: &ScreenVertex, b: &ScreenVertex, c: &ScreenVertex) {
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

fn build_cube_frame_packet(
    pkt: &mut GifPacket<256>,
    draw_fbp: u16,
    zbp: u16,
    tex0_bits: u64,
    model: &Mat4,
    mv: &Mat4,
    mvp: &Mat4,
) {
    pkt.clear();
    let ofx = coord_to_gs_fixed4(GS_ORIGIN_X, 0.0);
    let ofy = coord_to_gs_fixed4(GS_ORIGIN_Y, 0.0);

    // Framebuffer & Z-Buffer setup + clear (Z=0 with DEPTH_ALWAYS)
    let _ = pkt.push_ad(GsReg::Frame1, encode_frame(draw_fbp, 10, PixelStorageMode::Psmct32, 0));
    let _ = pkt.push_ad(GsReg::Zbuf1, encode_zbuf(zbp, PixelStorageMode::Psmz24, false));
    let _ = pkt.push_ad(GsReg::Xyoffset1, encode_xyoffset(ofx, ofy));
    let _ = pkt.push_ad(GsReg::Scissor1, encode_scissor(0, 639, 0, 447));
    let _ = pkt.push_ad(GsReg::Prmodecont, 1);
    let _ = pkt.push_ad(GsReg::Colclamp, 1);
    let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());

    // Clear screen & Z-Buffer to 0
    let _ = pkt.push_ad(GsReg::Prim, GsPrimConfig::flat(GsPrimType::Sprite).encode());
    let _ = pkt.push_ad(GsReg::Rgbaq, Rgba32::new(10, 16, 30, 0x80).to_gs_rgbaq(1.0));
    let _ = pkt.push_ad(
        GsReg::Xyz2,
        encode_xyz2(
            coord_to_gs_fixed4(0.0, GS_ORIGIN_X),
            coord_to_gs_fixed4(0.0, GS_ORIGIN_Y),
            0,
        ),
    );
    let _ = pkt.push_ad(
        GsReg::Xyz2,
        encode_xyz2(
            coord_to_gs_fixed4(SCREEN_W, GS_ORIGIN_X),
            coord_to_gs_fixed4(SCREEN_H, GS_ORIGIN_Y),
            0,
        ),
    );

    // Enable GEQUAL Z-test (method 2 = GEQUAL on GS) + bind swizzled PSMT8 texture & CLUT
    let z_gequal = GsTestConfig {
        depth_test_enable: true,
        depth_test_method: 2,
        ..GsTestConfig::DEPTH_ALWAYS
    };
    let _ = pkt.push_ad(GsReg::Test1, z_gequal.encode());
    let _ = pkt.push_ad(GsReg::Tex0_1, tex0_bits);
    let _ = pkt.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Repeat, ClampMode::Repeat));

    let textured_tri = GsPrimConfig {
        textured: true,
        ..GsPrimConfig::gouraud(GsPrimType::Triangle)
    };
    let _ = pkt.push_ad(GsReg::Prim, textured_tri.encode());

    let frustum = Frustum::from_mvp(mvp);
    if !frustum.intersects_sphere(Vec4::point(0.0, 0.0, 0.0), 1.8) {
        return;
    }

    let light_dir = Vec4::dir(0.4, 0.7, 0.6).normalize3();
    let mut f = 0;
    while f < CUBE_FACES.len() {
        let face = CUBE_FACES[f];
        let local_n = face_normal_vec4(face.normal);
        let view_n = mv.mul_vec4(local_n).normalize3();
        let view_p = mv.mul_vec4(Vec4::point(face.verts[0][0], face.verts[0][1], face.verts[0][2]));

        // Exact perspective view-space front-face test: face normal points toward eye (origin)
        if view_p.dot3(view_n) < 0.0 {
            let world_normal = model.mul_vec4(local_n).normalize3();
            let color = directional_gouraud_color(world_normal, light_dir, 0.25, face.tint);
            if let (Some(v0), Some(v1), Some(v2), Some(v3)) = (
                project_vertex(mvp, face.verts[0], QUAD_UVS[0]),
                project_vertex(mvp, face.verts[1], QUAD_UVS[1]),
                project_vertex(mvp, face.verts[2], QUAD_UVS[2]),
                project_vertex(mvp, face.verts[3], QUAD_UVS[3]),
            ) {
                emit_triangle(pkt, color, &v0, &v1, &v2);
                emit_triangle(pkt, color, &v0, &v2, &v3);
            }
        }
        f += 1;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ps2_main() -> ! {
    let mut vram = VramAllocator::new();
    let fb0 = vram
        .alloc_framebuffer(640, 448, PixelStorageMode::Psmct32)
        .expect("fb0");
    let fb1 = vram
        .alloc_framebuffer(640, 448, PixelStorageMode::Psmct32)
        .expect("fb1");
    let zb = vram
        .alloc_zbuffer(640, 448, PixelStorageMode::Psmz24)
        .expect("zb");
    vram.pin_current_watermark();

    let tex_alloc = vram
        .alloc_texture(TEX_SIZE as u16, TEX_SIZE as u16, PixelStorageMode::Psmt8)
        .expect("64x64 PSMT8");
    let clut_alloc = vram
        .alloc_clut(256, PixelStorageMode::Psmct32)
        .expect("256-entry CLUT");

    let tex0_bits = Tex0Config {
        tbp0: tex_alloc.tbp,
        tbw: tex_alloc.tbw,
        psm: PixelStorageMode::Psmt8,
        tw: log2_pow2(TEX_SIZE as u16).expect("pow2"),
        th: log2_pow2(TEX_SIZE as u16).expect("pow2"),
        use_alpha: false,
        tfx: TexFunction::Modulate,
        cbp: clut_alloc.tbp,
        cpsm: PixelStorageMode::Psmct32,
        csm2: false,
        csa: 0,
        cld: 1,
    }
    .encode();

    #[cfg(target_arch = "mips")]
    {
        use ps2_hal::mmio::to_dma_phys_addr;
        use ps2_hal::timer::{self, TimerClock};

        ps2_hal::gs_priv::hw::init_ntsc_640x448();
        ps2_hal::dmac::hw::enable_dmac();
        timer::hw::start_timer0(TimerClock::BusClkDiv256);

        // Generate & swizzle texture + CLUT, then upload via zero-copy DMA Chain Path 3
        unsafe {
            let tex_ref = &mut *core::ptr::addr_of_mut!(TEXTURE_SWIZZLED);
            let clut_ref = &mut *core::ptr::addr_of_mut!(TEXTURE_CLUT);
            generate_swizzled_checkerboard(tex_ref, clut_ref);

            let upload_buf = (&mut *core::ptr::addr_of_mut!(DMA_UPLOAD_BUF)).get_mut();
            let mut chain = DmaChainBuilder::new(upload_buf);
            // 64x64 PSMT8 swizzled uploads as 32x32 PSMCT32 (256 qwords)
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: tex_alloc.tbp,
                    dst_tbw: tex_alloc.tbw,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: (TEX_SIZE / 2) as u16,
                    height: (TEX_SIZE / 2) as u16,
                    src_phys_addr: to_dma_phys_addr(tex_ref.get().as_ptr() as usize),
                    src_qwc: ((TEX_SIZE * TEX_SIZE) / 16) as u16,
                },
            );
            // 256-entry PSMCT32 CLUT uploads as 16x16 PSMCT32 (64 qwords)
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: clut_alloc.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: 16,
                    height: 16,
                    src_phys_addr: to_dma_phys_addr(clut_ref.get().as_ptr() as usize),
                    src_qwc: 64,
                },
            );
            if let Ok(final_chain) = chain.finish_end() {
                ps2_dma::sender::hw::send_gif_chain(final_chain);
                ps2_dma::sender::hw::sync_all_graphics_dma();
            }
        }

        let mut db = GsDoubleBuffer::new_filtered(fb0.fbp, fb1.fbp, fb0.fbw, PixelStorageMode::Psmct32);
        db.present_and_swap();
        let proj = Mat4::perspective(core::f32::consts::FRAC_PI_3, SCREEN_W / SCREEN_H, 0.5, 50.0);
        let view = Mat4::translation(0.0, 0.0, -4.2);
        let vp = proj.mul_mat4(&view);

        let mut frame_pkt = GifPacket::<256>::new();
        let mut angle_y: f32 = 0.0;
        let mut angle_x: f32 = 0.4;

        loop {
            let t_start = timer::hw::read_timer0();
            let model = Mat4::rotation_y(angle_y).mul_mat4(&Mat4::rotation_x(angle_x));
            let mv = view.mul_mat4(&model);
            let mvp = vp.mul_mat4(&model);

            build_cube_frame_packet(&mut frame_pkt, db.draw_fbp(), zb.fbp, tex0_bits, &model, &mv, &mvp);
            ps2_dma::sender::hw::send_gif_normal(frame_pkt.finish_eop());
            ps2_dma::sender::hw::sync_all_graphics_dma();

            let t_end = timer::hw::read_timer0();
            unsafe {
                core::ptr::write_volatile(
                    core::ptr::addr_of_mut!(LAST_FRAME_TICKS),
                    timer::hw::elapsed_ticks(t_start, t_end),
                );
            }

            ps2_hal::gs_priv::hw::wait_vsync();
            db.present_and_swap();

            angle_y += 0.025;
            angle_x += 0.015;
            if angle_y > core::f32::consts::TAU {
                angle_y -= core::f32::consts::TAU;
            }
            if angle_x > core::f32::consts::TAU {
                angle_x -= core::f32::consts::TAU;
            }
        }
    }

    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (fb0, fb1, zb, tex0_bits, build_cube_frame_packet, generate_swizzled_checkerboard);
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
            core::arch::asm!(
                "nop", "nop", "nop", "nop", "nop", "nop",
                options(nomem, nostack)
            );
        }
        #[cfg(not(target_arch = "mips"))]
        core::hint::spin_loop();
    }
}
