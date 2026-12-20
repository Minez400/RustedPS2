#![no_std]
#![no_main]

use ps2::prelude::*;

const THEMES: [(Rgba32, Rgba32, &str); 3] = [
    (rgb(14, 22, 42), CYAN, "PS2 Midnight"),
    (rgb(24, 14, 38), MAGENTA, "Retro Synth"),
    (rgb(12, 30, 24), GREEN, "Matrix CRT"),
];

#[ps2::main]
fn main() {
    let mut theme = 0usize;
    let mut pulse = 0.0f32;

    while next_frame() {
        pulse += 2.2 * dt();

        if pad(0).just_pressed(Btn::Cross) {
            theme = (theme + 1) % THEMES.len();
        }

        let (bg, accent, name) = THEMES[theme];
        set_clear_color(bg);

        let (sw, sh) = screen_size();
        let cx = (sw as f32) * 0.5;
        let cy = (sh as f32) * 0.5;

        draw_panel(cx - 210.0, cy - 75.0, 420.0, 150.0, rgba(8, 12, 22, 0x68), accent);
        text_center!(cx, cy - 46.0, 2.0, WHITE, "Hello, PlayStation 2!");
        text_center!(cx, cy - 8.0, 1.0, accent, "RustedPS2 SDK - Tema: {}", name);

        let bar = 0.5 + 0.5 * sin(pulse);
        draw_progress_bar(cx - 140.0, cy + 16.0, 280.0, 14.0, bar, rgb(22, 30, 48), accent);

        text_center!(cx, cy + 44.0, 1.0, GRAY, "[X] Trocar cor  |  {:.1} FPS", fps());
    }
}