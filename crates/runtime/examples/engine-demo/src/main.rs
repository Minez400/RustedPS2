#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main]
fn main() {
    let center = spawn_colored_cube([0.0, -0.15, 0.0], 1.15, rgb(255, 240, 225));
    let orb_a = spawn_colored_cube([-2.5, 0.4, 0.0], 0.55, rgb(110, 235, 255));
    let orb_b = spawn_colored_cube([2.5, -0.4, 0.0], 0.55, rgb(255, 150, 195));

    let mut t = 0.0f32;
    let mut hires = true;

    while next_frame() {
        let dt = dt();
        t += 1.3 * dt;

        if pad(0).just_pressed(Btn::Select) {
            hires = !hires;
            set_resolution(if hires {
                Res::Ntsc640x448
            } else {
                Res::Ntsc320x224
            });
        }

        rotate(center, 0.7 * dt, 1.1 * dt, 0.0);
        set_pos(orb_a, [cos(t) * 2.55, sin(t * 1.4) * 0.65, sin(t) * 1.6]);
        rotate(orb_a, 1.4 * dt, -1.8 * dt, 0.0);
        set_pos(orb_b, [-cos(t) * 2.55, -sin(t * 1.4) * 0.65, -sin(t) * 1.6]);
        rotate(orb_b, -1.2 * dt, 1.5 * dt, 0.3 * dt);

        set_camera([sin(t * 0.35) * 0.8, 0.85, 6.2], [0.0, -0.1, 0.0]);
        draw_scene();

        show_debug();
        let (_, sh) = screen_size();
        text!(
            16,
            sh.saturating_sub(24),
            CYAN,
            "{} | {:.1} FPS | RAM: {}/{} MB | VRAM: {} KB",
            resolution_name(),
            fps(),
            free_ram_kb() / 1024,
            total_ram_mb() as u32,
            free_vram_kb()
        );
    }
}
