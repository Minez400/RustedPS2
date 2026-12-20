//! Authentic PlayStation 2 DualShock 2 silhouette with clean non-overlapping triggers,
//! sculpted satin-black grips, 12-button pressure glow, and live rumble shake.

use ps2::draw::{BlendMode, Draw};
use ps2::prelude::*;

use crate::ui_shapes::{draw_button_disc, draw_dpad_petal, draw_pill, draw_ps_symbol};
use crate::PadTestState;

const SHELL_DARK: Rgba32 = rgb(16, 20, 30);
const SHELL_MID: Rgba32 = rgb(28, 35, 50);
const SHELL_LIGHT: Rgba32 = rgb(44, 54, 76);
const SHELL_RIM: Rgba32 = rgb(88, 112, 152);
const WELL_BG: Rgba32 = rgb(10, 13, 22);

pub fn draw_controller_diagram(
    st: &PadTestState,
    p: PadHandle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    t: f32,
) {
    // Subtle visual vibration feedback when motors run
    let shake_x = if st.large_motor > 0 {
        sin(t * 58.0) * (st.large_motor as f32 / 255.0) * 2.4
    } else if st.small_motor {
        sin(t * 96.0) * 1.0
    } else {
        0.0
    };
    let shake_y = if st.large_motor > 0 {
        cos(t * 64.0) * (st.large_motor as f32 / 255.0) * 1.5
    } else {
        0.0
    };

    let cx = x + w * 0.5 + shake_x;
    let cy = y + h * 0.52 + shake_y;

    // 1. Stacked Shoulder Triggers (L2/L1 & R2/R1) cleanly ABOVE the top housing (zero overlap!)
    draw_shoulder([cx - 116.0, cy - 104.0, 62.0, 16.0], "L2", p.down(Btn::L2), p.pressure_f32(Btn::L2), ORANGE);
    draw_shoulder([cx - 118.0, cy - 83.0, 66.0, 16.0], "L1", p.down(Btn::L1), p.pressure_f32(Btn::L1), CYAN);
    draw_shoulder([cx + 54.0, cy - 104.0, 62.0, 16.0], "R2", p.down(Btn::R2), p.pressure_f32(Btn::R2), ORANGE);
    draw_shoulder([cx + 52.0, cy - 83.0, 66.0, 16.0], "R1", p.down(Btn::R1), p.pressure_f32(Btn::R1), CYAN);

    // 2. Sculpted DualShock 2 ergonomic shell
    draw_shell(cx, cy);

    // 3. Center bridge: DUALSHOCK 2 badge, SELECT pill, START triangle, red ANALOG LED
    draw_center_controls(p, cx, cy);

    // 4. Left D-Pad (recessed circular well + 4 pressure-reactive petals)
    let lx = cx - 84.0;
    let ly = cy - 14.0;
    Draw::circle(lx, ly, 33.0, WELL_BG, true);
    Draw::circle(lx, ly, 33.0, rgb(52, 66, 94), false);
    draw_dpad_petal(lx, ly, Btn::Up, p.down(Btn::Up), p.pressure_f32(Btn::Up));
    draw_dpad_petal(lx, ly, Btn::Down, p.down(Btn::Down), p.pressure_f32(Btn::Down));
    draw_dpad_petal(lx, ly, Btn::Left, p.down(Btn::Left), p.pressure_f32(Btn::Left));
    draw_dpad_petal(lx, ly, Btn::Right, p.down(Btn::Right), p.pressure_f32(Btn::Right));
    Draw::circle(lx, ly, 4.5, rgb(16, 20, 32), true);

    // 5. Right PlayStation Face Buttons (authentic Sony colors + pressure glow)
    let rx = cx + 84.0;
    let ry = cy - 14.0;
    Draw::circle(rx, ry, 34.0, WELL_BG, true);
    Draw::circle(rx, ry, 34.0, rgb(52, 66, 94), false);

    let face_buttons = [
        (rx, ry - 20.0, Btn::Triangle, rgb(44, 214, 134)), // Sony Emerald Green
        (rx + 20.0, ry, Btn::Circle, rgb(240, 74, 82)),    // Sony Coral Red
        (rx, ry + 20.0, Btn::Cross, rgb(92, 168, 255)),    // Sony Sky Blue
        (rx - 20.0, ry, Btn::Square, rgb(232, 108, 196)),  // Sony Rose Pink
    ];
    for (bx, by, btn, col) in face_buttons {
        let active = p.down(btn);
        let pres = p.pressure_f32(btn);
        draw_button_disc(bx, by, 10.5, active, pres, col);
        draw_ps_symbol(bx, by, 6.2, btn, if active { WHITE } else { col });
    }

    // 6. Twin DualShock 2 Analog Thumbsticks (with live displacement & L3/R3 ring)
    draw_analog_stick(cx - 38.0, cy + 36.0, 23.0, "L", p.left_stick(), p.down(Btn::L3));
    draw_analog_stick(cx + 38.0, cy + 36.0, 23.0, "R", p.right_stick(), p.down(Btn::R3));
}

fn draw_shell(cx: f32, cy: f32) {
    // Soft ambient shadow
    Draw::circle(cx - 84.0, cy - 8.0, 47.0, rgba(0, 0, 0, 0x2E), true);
    Draw::circle(cx + 84.0, cy - 8.0, 47.0, rgba(0, 0, 0, 0x2E), true);

    // Sculpted angled grips (ergonomic DualShock 2 handles with beveled highlight)
    let lgrip = [
        [cx - 122.0, cy - 4.0],
        [cx - 70.0, cy + 12.0],
        [cx - 94.0, cy + 88.0],
        [cx - 138.0, cy + 72.0],
    ];
    let rgrip = [
        [cx + 70.0, cy + 12.0],
        [cx + 122.0, cy - 4.0],
        [cx + 138.0, cy + 72.0],
        [cx + 94.0, cy + 88.0],
    ];
    Draw::quad(lgrip, [SHELL_MID, SHELL_LIGHT, SHELL_DARK, SHELL_DARK], BlendMode::Alpha);
    Draw::quad(rgrip, [SHELL_LIGHT, SHELL_MID, SHELL_DARK, SHELL_DARK], BlendMode::Alpha);
    Draw::circle(cx - 116.0, cy + 79.0, 22.5, SHELL_DARK, true);
    Draw::circle(cx + 116.0, cy + 79.0, 22.5, SHELL_DARK, true);
    // Subtle outer rim along grips
    Draw::line(cx - 122.0, cy - 2.0, cx - 138.0, cy + 72.0, rgb(64, 82, 114));
    Draw::line(cx + 122.0, cy - 2.0, cx + 138.0, cy + 72.0, rgb(64, 82, 114));

    // Sculpted center body bridge
    Draw::rect_gradient(cx - 84.0, cy - 52.0, 168.0, 82.0, SHELL_LIGHT, SHELL_DARK);
    Draw::line(cx - 56.0, cy - 52.0, cx + 56.0, cy - 52.0, SHELL_RIM);

    // Twin main circular housings (D-Pad left, Face buttons right)
    Draw::circle(cx - 84.0, cy - 14.0, 45.0, SHELL_RIM, true);
    Draw::circle(cx - 84.0, cy - 14.0, 43.0, SHELL_MID, true);
    Draw::circle(cx + 84.0, cy - 14.0, 45.0, SHELL_RIM, true);
    Draw::circle(cx + 84.0, cy - 14.0, 43.0, SHELL_MID, true);

    // Twin lower analog stick lobes
    Draw::circle(cx - 38.0, cy + 36.0, 29.0, SHELL_RIM, true);
    Draw::circle(cx - 38.0, cy + 36.0, 27.0, SHELL_DARK, true);
    Draw::circle(cx + 38.0, cy + 36.0, 29.0, SHELL_RIM, true);
    Draw::circle(cx + 38.0, cy + 36.0, 27.0, SHELL_DARK, true);
}

fn draw_shoulder(rect: [f32; 4], label: &str, active: bool, pres: f32, accent: Rgba32) {
    let [x, y, w, h] = rect;
    let ratio = if pres > 0.0 {
        pres
    } else if active {
        1.0
    } else {
        0.0
    };
    if ratio > 0.04 {
        draw_pill(x - 2.0, y - 2.0, w + 4.0, h + 4.0, rgba(accent.r, accent.g, accent.b, 0x2E));
    }
    draw_pill(x, y, w, h, rgb(22, 30, 46));
    if ratio > 0.04 {
        let fw = (w * ratio).max(h);
        draw_pill(x, y, fw.min(w), h, accent);
    }
    text_center!(x + w * 0.5, y + 4.0, 1.0, if ratio > 0.45 { BLACK } else { WHITE }, "{}", label);
}

fn draw_center_controls(p: PadHandle, cx: f32, cy: f32) {
    text_center!(cx, cy - 42.0, 1.0, rgb(126, 154, 194), "DUALSHOCK 2");

    // SELECT rectangle button
    let sel = p.down(Btn::Select);
    draw_pill(cx - 34.0, cy - 20.0, 22.0, 9.0, if sel { YELLOW } else { rgb(50, 62, 86) });
    text_center!(cx - 23.0, cy - 7.0, 1.0, if sel { YELLOW } else { rgb(134, 148, 174) }, "SEL");

    // START iconic right-pointing triangle
    let sta = p.down(Btn::Start);
    let sta_col = if sta { YELLOW } else { rgb(50, 62, 86) };
    Draw::triangle(
        [cx + 12.0, cy - 21.0],
        [cx + 12.0, cy - 10.0],
        [cx + 32.0, cy - 15.5],
        [sta_col, sta_col, sta_col],
        BlendMode::Alpha,
    );
    text_center!(cx + 22.0, cy - 7.0, 1.0, if sta { YELLOW } else { rgb(134, 148, 174) }, "STA");

    // Authentic red ANALOG LED + recessed button
    let connected = p.is_connected();
    if connected {
        Draw::circle(cx, cy + 5.0, 6.5, rgba(255, 48, 48, 0x28), true);
    }
    Draw::circle(cx, cy + 5.0, 3.0, if connected { RED } else { rgb(48, 22, 26) }, true);
    draw_pill(cx - 10.0, cy + 12.0, 20.0, 6.0, rgb(34, 42, 60));
    text_center!(cx, cy + 20.0, 1.0, rgb(118, 134, 162), "ANALOG");
}

fn draw_analog_stick(cx: f32, cy: f32, r: f32, tag: &str, axis: [f32; 2], click: bool) {
    Draw::circle(cx, cy, r, WELL_BG, true);
    Draw::circle(cx, cy, r, if click { YELLOW } else { rgb(56, 76, 110) }, false);

    let travel = r - 8.5;
    let px = cx + axis[0].clamp(-1.0, 1.0) * travel;
    let py = cy + axis[1].clamp(-1.0, 1.0) * travel;
    Draw::line(cx, cy, px, py, rgb(48, 148, 214));

    let rim = if click { YELLOW } else { rgb(72, 184, 245) };
    Draw::circle(px, py, 9.5, rim, true);
    Draw::circle(px, py, 8.0, if click { rgb(66, 56, 22) } else { rgb(26, 34, 52) }, true);
    Draw::circle(px - 2.0, py - 2.0, 3.6, rgba(255, 255, 255, 0x1A), true);
    text_center!(px, py - 3.5, 1.0, WHITE, "{}", tag);
}
