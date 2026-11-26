#![no_std]
#![no_main]

use ps2::prelude::*;

const THEMES: [(Rgba32, Rgba32, Rgba32); 3] = [
    (rgb(10, 18, 36), rgba(14, 30, 58, 96), CYAN),
    (rgb(22, 16, 10), rgba(44, 28, 12, 96), YELLOW),
    (rgb(22, 10, 28), rgba(42, 14, 48, 96), MAGENTA),
];

const MENU_ITEMS: [&str; 4] = [
    "1. Alternar Tema de Cores",
    "2. Alternar Sombra no Título",
    "3. Alternar Resolução (640x448 <-> 320x224)",
    "4. Alternar Framebuffer (32-bit <-> 16-bit)",
];

#[ps2::main]
fn main() {
    let mut theme_idx = 0usize;
    let mut show_shadow = true;
    let mut is_320 = false;
    let mut is_16bit = false;
    let mut pulse = 0.0f32;
    let mut menu = MenuState::new(MENU_ITEMS.len());

    let decor = spawn_colored_cube([2.2, 0.0, -1.0], 0.9, CYAN);
    set_camera([0.0, 0.8, 6.2], [0.0, 0.0, 0.0]);
    set_clear_color(THEMES[theme_idx].0);

    while next_frame() {
        pulse += dt();
        rotate(decor, 0.4 * dt(), 0.9 * dt(), 0.2 * dt());

        if let MenuAction::Confirmed(idx) = update_menu(&mut menu, 0) {
            match idx {
                0 => {
                    theme_idx = (theme_idx + 1) % THEMES.len();
                    set_clear_color(THEMES[theme_idx].0);
                }
                1 => show_shadow = !show_shadow,
                2 => {
                    is_320 = !is_320;
                    let target = if is_320 {
                        Res::Ntsc320x224
                    } else {
                        Res::Ntsc640x448
                    };
                    let _ = set_resolution(target);
                }
                _ => {
                    is_16bit = !is_16bit;
                    let _ = set_16bit_color(is_16bit);
                }
            }
        }

        draw_scene();

        let (sw, sh) = screen_size();
        let w = sw as f32;
        let h = sh as f32;
        let (_bg, panel_bg, accent) = THEMES[theme_idx];
        let header_h = if h < 260.0 { 48.0 } else { 66.0 };

        // Header panel with PT-BR centered and scaled text
        draw_panel(12.0, 10.0, w - 24.0, header_h, panel_bg, accent);
        if show_shadow {
            text_shadow!(24.0, 18.0, accent, "RUSTEDPS2 TEXT & HUD");
        } else {
            text_scaled!(24.0, 18.0, 1.5, accent, "RUSTEDPS2 TEXT & HUD");
        }
        text_center!(w * 0.5, header_h - 8.0, WHITE, "Olá PS2! Ação, Coração & Pontuação");
        text_right!(w - 20.0, 18.0, YELLOW, "{:.1} FPS | {}", fps(), resolution_name());

        // Interactive D-Pad menu panel
        let menu_y = header_h + 18.0;
        let menu_h = (h - menu_y - 62.0).max(76.0);
        draw_panel(12.0, menu_y, w - 24.0, menu_h, panel_bg, accent);
        text!(24.0, menu_y + 10.0, CYAN, "Menu DualShock (Cima/Baixo + X):");

        let step = if h < 260.0 { 14.0 } else { 20.0 };
        for (idx, label) in MENU_ITEMS.iter().enumerate() {
            let y = menu_y + 28.0 + (idx as f32) * step;
            let active = idx == menu.selected();
            let col = if active { YELLOW } else { WHITE };
            let prefix = if active { ">" } else { " " };
            text!(24.0, y, col, "{prefix} {label}");
        }

        // Animated progress gauge aligned dynamically inside bottom panel
        let bar_y = menu_y + menu_h - 22.0;
        let ratio = 0.5 + 0.5 * sin(pulse * 2.0);
        draw_progress_bar(24.0, bar_y, w - 120.0, 10.0, ratio, GRAY, accent);
        text_right!(w - 24.0, bar_y + 1.0, GREEN, "{}%", (ratio * 100.0) as u32);

        debug_line!("RAM Livre: {} KB | VRAM Livre: {} KB", free_ram_kb(), free_vram_kb());
        show_debug();
    }
}
