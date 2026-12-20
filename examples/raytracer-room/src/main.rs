#![no_std]
#![no_main]

mod math;
mod renderer;
mod scene;
mod scene_geom;
mod scene_shade;

use ps2::draw::{BlendMode, Draw, TexFilter};
use ps2::prelude::*;
use ps2::screen::Screen;

use renderer::{OrbitCamera, ProgressiveRenderer, FB_H, FB_W};
use scene::RoomScene;

static RENDERER: StaticSlot<ProgressiveRenderer> = StaticSlot::new(ProgressiveRenderer::new());

#[ps2::main]
fn main() {
    Screen::set_dither(false);
    Screen::clear(rgb(6, 8, 14));

    let Some(fb_tex) = Draw::create_rgba_texture("ray_fb", FB_W as u16, FB_H as u16) else {
        loop {
            if !next_frame() {
                break;
            }
            text!(24.0, 24.0, RED, "Falha ao alocar textura VRAM para raytracer!");
        }
        return;
    };

    let rt = RENDERER.take().expect("raytracer renderer initialized once");
    let mut scene = RoomScene::new();
    let mut cam = OrbitCamera::DEFAULT;
    let mut bilinear = true;

    rt.render_live_preview(&scene, &cam);
    Draw::update_rgba_texture(fb_tex, rt.rgba.get());

    while next_frame() {
        let p0 = pad(0);
        let dt = dt();
        let mut dirty = false;

        // 1. Camera orbit (D-Pad / Left Stick) and zoom (L1 / R1)
        let mv = p0.move_axis();
        if math::abs_f32(mv[0]) > 0.01 || math::abs_f32(mv[1]) > 0.01 {
            cam.yaw = (cam.yaw - mv[0] * 1.45 * dt).clamp(-0.95, 0.95);
            cam.pitch = (cam.pitch - mv[1] * 1.15 * dt).clamp(-0.52, 0.58);
            dirty = true;
        }
        let zoom_in = if p0.down(Btn::R1) { 1.0 } else { 0.0 };
        let zoom_out = if p0.down(Btn::L1) { 1.0 } else { 0.0 };
        if zoom_in != zoom_out {
            cam.dist = (cam.dist + (zoom_out - zoom_in) * 1.4 * dt).clamp(1.25, 2.75);
            dirty = true;
        }

        // 2. Ceiling area light position (Right Stick)
        let rs = p0.right_stick_deadzone(0.18);
        if math::abs_f32(rs[0]) > 0.01 || math::abs_f32(rs[1]) > 0.01 {
            scene.light_pos.x = (scene.light_pos.x + rs[0] * 1.4 * dt).clamp(-0.95, 0.95);
            scene.light_pos.z = (scene.light_pos.z + rs[1] * 1.4 * dt).clamp(-0.95, 0.95);
            dirty = true;
        }

        // 3. Interactive material / theme / render toggles
        if p0.just_pressed(Btn::Cross) {
            scene.max_bounces = (scene.max_bounces % 4) + 1;
            dirty = true;
        }
        if p0.just_pressed(Btn::Square) {
            scene.cycle_theme();
            dirty = true;
        }
        if p0.just_pressed(Btn::Circle) {
            scene.checker_floor = !scene.checker_floor;
            dirty = true;
        }
        if p0.just_pressed(Btn::Triangle) {
            bilinear = !bilinear;
        }
        if p0.just_pressed(Btn::Start) {
            scene = RoomScene::new();
            cam = OrbitCamera::DEFAULT;
            dirty = true;
        }

        // 4. Adaptive raytracing + DMA PATH3 upload to GS VRAM
        if dirty {
            rt.render_live_preview(&scene, &cam);
        } else {
            rt.step_progressive(&scene, &cam);
        }
        Draw::update_rgba_texture(fb_tex, rt.rgba.get());

        // 5. Present upscaled raytraced framebuffer + compact translucent HUD
        let (sw, sh) = screen_size();
        let w = sw as f32;
        let h = sh as f32;
        let filter = if bilinear {
            TexFilter::Linear
        } else {
            TexFilter::Nearest
        };
        Draw::sprite_rotated(
            fb_tex,
            w * 0.5,
            h * 0.5,
            w,
            h,
            0.0,
            WHITE,
            filter,
            BlendMode::Opaque,
        );

        draw_panel(10.0, 10.0, 356.0, 56.0, rgba(8, 12, 20, 0x62), CYAN);
        text_shadow!(
            20.0,
            18.0,
            WHITE,
            "Raytracer Sala | {} | {:.0} FPS",
            scene.theme.label(),
            fps()
        );
        text!(
            20.0,
            34.0,
            CYAN,
            "Res: {}x{} | Amostras: {} | Reflexos: {}",
            FB_W,
            FB_H,
            rt.samples,
            scene.max_bounces
        );
        text!(
            20.0,
            49.0,
            GRAY,
            "Filtro: {} | Piso: {} | CPU: {:.0}%",
            if bilinear { "Bilinear" } else { "Nearest" },
            if scene.checker_floor { "Xadrez" } else { "Fosco" },
            cpu_usage()
        );

        draw_rect(0.0, h - 22.0, w, 22.0, rgba(6, 10, 18, 0x66));
        text!(
            12.0,
            h - 15.0,
            YELLOW,
            "[L-Stick/D-Pad] Cam  [R-Stick] Luz  [L1/R1] Zoom  [X] Reflexos  [#] Tema  [O] Piso  [^] Filtro"
        );
    }
}
