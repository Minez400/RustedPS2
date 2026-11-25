#![no_std]
#![no_main]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

use core::panic::PanicInfo;

use ps2_formats::{PixelStorageMode, Rgba32};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_frame, encode_scissor, encode_xyoffset, encode_xyz2, encode_zbuf,
    GsPrimConfig, GsPrimType, GsReg, GsTestConfig,
};

const SCREEN_W: f32 = 640.0;
const SCREEN_H: f32 = 448.0;
const GS_ORIGIN_X: f32 = 2048.0 - (SCREEN_W * 0.5);
const GS_ORIGIN_Y: f32 = 2048.0 - (SCREEN_H * 0.5);

/// Fast pure-`f32` sine approximation on `[-PI, PI]` so R5900 uses hardware COP1 `*.s` ops only.
fn fast_sin_f32(mut x: f32) -> f32 {
    const PI: f32 = core::f32::consts::PI;
    const TWO_PI: f32 = core::f32::consts::TAU;
    const B: f32 = 4.0 / PI;
    const C: f32 = -4.0 / (PI * PI);
    const P: f32 = 0.225;

    while x > PI {
        x -= TWO_PI;
    }
    while x < -PI {
        x += TWO_PI;
    }
    let abs_x = if x < 0.0 { -x } else { x };
    let y = B * x + C * x * abs_x;
    let abs_y = if y < 0.0 { -y } else { y };
    P * (y * abs_y - y) + y
}

#[inline]
fn fast_cos_f32(x: f32) -> f32 {
    fast_sin_f32(x + core::f32::consts::FRAC_PI_2)
}

fn build_gs_env_packet(pkt: &mut GifPacket<16>) {
    pkt.clear();
    let ofx = coord_to_gs_fixed4(GS_ORIGIN_X, 0.0);
    let ofy = coord_to_gs_fixed4(GS_ORIGIN_Y, 0.0);
    let _ = pkt.push_ad(GsReg::Frame1, encode_frame(0, 10, PixelStorageMode::Psmct32, 0));
    let _ = pkt.push_ad(GsReg::Zbuf1, encode_zbuf(140, PixelStorageMode::Psmz24, false));
    let _ = pkt.push_ad(GsReg::Xyoffset1, encode_xyoffset(ofx, ofy));
    let _ = pkt.push_ad(GsReg::Scissor1, encode_scissor(0, 639, 0, 447));
    let _ = pkt.push_ad(GsReg::Prmodecont, 1);
    let _ = pkt.push_ad(GsReg::Colclamp, 1);
    let _ = pkt.push_ad(GsReg::Dthe, 0);
    let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
}

fn build_frame_packet(pkt: &mut GifPacket<24>, angle: f32) {
    pkt.clear();

    // 1. Clear 640x448 framebuffer via GS Sprite primitive (midnight PS2 blue)
    let clear_color = Rgba32::new(14, 22, 42, 0x80);
    let _ = pkt.push_ad(GsReg::Prim, GsPrimConfig::flat(GsPrimType::Sprite).encode());
    let _ = pkt.push_ad(GsReg::Rgbaq, clear_color.to_gs_rgbaq(1.0));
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

    // 2. Draw rotating Gouraud-shaded RGB triangle
    let cx = SCREEN_W * 0.5;
    let cy = SCREEN_H * 0.5;
    let radius = 150.0f32;
    let step = core::f32::consts::TAU / 3.0;
    let colors = [
        Rgba32::new(255, 64, 64, 0x80),
        Rgba32::new(64, 255, 96, 0x80),
        Rgba32::new(64, 140, 255, 0x80),
    ];

    let _ = pkt.push_ad(
        GsReg::Prim,
        GsPrimConfig::gouraud(GsPrimType::Triangle).encode(),
    );

    let mut i = 0usize;
    while i < 3 {
        let a = angle + (i as f32) * step;
        let vx = cx + fast_cos_f32(a) * radius;
        let vy = cy + fast_sin_f32(a) * radius;
        let _ = pkt.push_ad(GsReg::Rgbaq, colors[i].to_gs_rgbaq(1.0));
        let _ = pkt.push_ad(
            GsReg::Xyz2,
            encode_xyz2(
                coord_to_gs_fixed4(vx, GS_ORIGIN_X),
                coord_to_gs_fixed4(vy, GS_ORIGIN_Y),
                1,
            ),
        );
        i += 1;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ps2_main() -> ! {
    #[cfg(target_arch = "mips")]
    {
        ps2_hal::gs_priv::hw::init_ntsc_640x448();
        ps2_hal::dmac::hw::enable_dmac();

        let mut env_pkt = GifPacket::<16>::new();
        build_gs_env_packet(&mut env_pkt);
        ps2_hal::dmac::hw::send_gif_normal(env_pkt.finish_eop());

        let mut frame_pkt = GifPacket::<24>::new();
        let mut angle: f32 = 0.0;

        loop {
            build_frame_packet(&mut frame_pkt, angle);
            ps2_hal::dmac::hw::send_gif_normal(frame_pkt.finish_eop());
            ps2_hal::gs_priv::hw::wait_vsync();

            angle += 0.035;
            if angle > core::f32::consts::TAU {
                angle -= core::f32::consts::TAU;
            }
        }
    }

    #[cfg(not(target_arch = "mips"))]
    {
        let mut env_pkt = GifPacket::<16>::new();
        build_gs_env_packet(&mut env_pkt);
        let _ = env_pkt.finish_eop();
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
