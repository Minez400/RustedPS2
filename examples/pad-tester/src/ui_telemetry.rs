//! Bottom telemetry dock: all 12 DualShock 2 analog pressure channels (0-255), Rumble meters & 16/16 checklist.

use ps2::prelude::*;

use crate::ui_shapes::{draw_glass_card, draw_pill, draw_pill_bar};
use crate::{PadTestState, ALL_BUTTONS};

/// All 12 real PlayStation 2 DualShock 2 pressure-sensitive buttons (4 D-Pad + 4 Face + 4 Shoulders).
const PRESSURE_12: [(Btn, &str, Rgba32); 12] = [
    (Btn::Up, "UP", CYAN),
    (Btn::Down, "DN", CYAN),
    (Btn::Left, "LT", CYAN),
    (Btn::Right, "RT", CYAN),
    (Btn::Cross, "X ", rgb(92, 168, 255)),
    (Btn::Circle, "O ", rgb(240, 74, 82)),
    (Btn::Square, "[]", rgb(232, 108, 196)),
    (Btn::Triangle, "/\\", rgb(44, 214, 134)),
    (Btn::L1, "L1", rgb(76, 196, 255)),
    (Btn::L2, "L2", ORANGE),
    (Btn::R1, "R1", rgb(76, 196, 255)),
    (Btn::R2, "R2", ORANGE),
];

pub fn draw_telemetry_panel(
    st: &PadTestState,
    p: PadHandle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) {
    let left_w = 364.0;
    let right_x = x + left_w + 10.0;
    let right_w = w - left_w - 10.0;

    // Left Card: All 12 DualShock 2 Analog Pressure Sensors (0..=255 raw scale, PadTest standard!)
    draw_glass_card(x, y, left_w, h, CYAN);
    text!(x + 10.0, y + 9.0, CYAN, "PRESSAO ANALOGICA (12 BOTOES)");
    text_right!(x + left_w - 10.0, y + 9.0, rgb(132, 156, 190), "0-255 RAW");

    let col_w = (left_w - 28.0) / 3.0;
    for (i, &(btn, lbl, col)) in PRESSURE_12.iter().enumerate() {
        let col_idx = i / 4;
        let row_idx = i % 4;
        let bx = x + 10.0 + (col_idx as f32) * (col_w + 4.0);
        let by = y + 28.0 + (row_idx as f32) * 21.0;

        let raw_u8 = p.pressure_u8(btn);
        let effective = if raw_u8 > 0 {
            raw_u8
        } else if p.down(btn) {
            255
        } else {
            0
        };
        let ratio = (effective as f32) / 255.0;

        text!(bx, by + 2.0, col, "{}", lbl);
        draw_pill_bar(
            bx + 18.0,
            by + 2.0,
            col_w - 46.0,
            9.0,
            ratio,
            rgb(20, 28, 44),
            col,
        );
        text_right!(
            bx + col_w - 2.0,
            by + 2.0,
            if effective > 0 { WHITE } else { GRAY },
            "{:3}",
            effective
        );
    }

    // Right Card: Dual-Motor Rumble Meters + 16-Button Hardware Checklist
    draw_glass_card(right_x, y, right_w, h, ORANGE);
    text!(right_x + 10.0, y + 9.0, ORANGE, "RUMBLE");
    draw_pill_bar(
        right_x + 56.0,
        y + 9.0,
        right_w - 134.0,
        9.0,
        st.large_motor as f32 / 255.0,
        rgb(20, 28, 44),
        ORANGE,
    );
    draw_pill(
        right_x + right_w - 70.0,
        y + 7.0,
        60.0,
        13.0,
        if st.small_motor { YELLOW } else { rgb(24, 32, 50) },
    );
    text_center!(
        right_x + right_w - 40.0,
        y + 10.0,
        1.0,
        if st.small_motor { BLACK } else { GRAY },
        "PEQ {}",
        if st.small_motor { "ON" } else { "OFF" }
    );

    // 16-Button Pill Matrix (4 rows x 4 cols)
    let cell_w = (right_w - 20.0) / 4.0;
    for (i, &(btn, lbl)) in ALL_BUTTONS.iter().enumerate() {
        let cx = right_x + 10.0 + ((i % 4) as f32) * cell_w;
        let cy = y + 29.0 + ((i / 4) as f32) * 21.0;
        let held = p.down(btn);
        let done = st.is_tested(i);
        let bg = if held {
            YELLOW
        } else if done {
            rgb(24, 82, 54)
        } else {
            rgb(20, 28, 44)
        };
        let fg = if held {
            BLACK
        } else if done {
            GREEN
        } else {
            rgb(112, 128, 156)
        };
        draw_pill(cx, cy, cell_w - 5.0, 16.0, bg);
        text_center!(cx + (cell_w - 5.0) * 0.5, cy + 4.5, 1.0, fg, "{}", lbl);
    }
}
