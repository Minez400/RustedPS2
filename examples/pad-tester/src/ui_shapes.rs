//! Reusable smooth 2D UI primitives (rounded pills, glowing discs, PlayStation symbols, D-pad petals).

use ps2::draw::{BlendMode, Draw};
use ps2::prelude::*;

/// Draws a filled horizontal capsule/pill with semicircular endcaps.
pub fn draw_pill(x: f32, y: f32, w: f32, h: f32, color: Rgba32) {
    let r = (h * 0.5).min(w * 0.5);
    let cy = y + h * 0.5;
    Draw::circle(x + r, cy, r, color, true);
    Draw::circle(x + w - r, cy, r, color, true);
    if w > r * 2.0 {
        Draw::rect(x + r, y, w - r * 2.0, h, color);
    }
}

/// Draws a sleek dark glass card with subtle gradient fill and bright top accent bar.
pub fn draw_glass_card(x: f32, y: f32, w: f32, h: f32, accent: Rgba32) {
    let top = rgba(16, 24, 42, 0x74);
    let bot = rgba(10, 15, 28, 0x78);
    Draw::rect_gradient(x, y, w, h, top, bot);
    draw_rect_outline(x, y, w, h, 1.0, rgba(72, 104, 152, 0x5A));
    draw_rect(x + 1.0, y + 1.0, w - 2.0, 2.0, accent);
}

/// Draws a rounded pill progress bar.
pub fn draw_pill_bar(x: f32, y: f32, w: f32, h: f32, ratio: f32, bg: Rgba32, fill: Rgba32) {
    draw_pill(x, y, w, h, bg);
    let r = ratio.clamp(0.0, 1.0);
    if r > 0.02 {
        let fw = (w * r).max(h);
        draw_pill(x, y, fw.min(w), h, fill);
    }
}

/// Draws a soft pressure-reactive circular glow + shaded DualShock 2 button disc.
pub fn draw_button_disc(cx: f32, cy: f32, r: f32, active: bool, pressure: f32, accent: Rgba32) {
    let p = if pressure > 0.0 {
        pressure
    } else if active {
        1.0
    } else {
        0.0
    };
    if p > 0.04 {
        let glow_r = r + 3.0 + p * 5.5;
        Draw::circle(cx, cy, glow_r, rgba(accent.r, accent.g, accent.b, 0x2A), true);
    }
    let body = if active { rgb(46, 58, 84) } else { rgb(18, 22, 34) };
    Draw::circle(
        cx,
        cy,
        r + 1.4,
        if active { accent } else { rgb(58, 70, 96) },
        true,
    );
    Draw::circle(cx, cy, r, body, true);
    Draw::circle(cx, cy - r * 0.28, r * 0.58, rgba(255, 255, 255, 0x0E), true);
}

/// Draws a crisp geometric PlayStation symbol centered at `(cx, cy)`.
pub fn draw_ps_symbol(cx: f32, cy: f32, r: f32, btn: Btn, color: Rgba32) {
    match btn {
        Btn::Triangle => {
            let p0 = [cx, cy - r];
            let p1 = [cx - r * 0.90, cy + r * 0.72];
            let p2 = [cx + r * 0.90, cy + r * 0.72];
            Draw::line(p0[0], p0[1], p1[0], p1[1], color);
            Draw::line(p1[0], p1[1], p2[0], p2[1], color);
            Draw::line(p2[0], p2[1], p0[0], p0[1], color);
            Draw::line(p0[0], p0[1] + 1.0, p1[0] + 1.0, p1[1] - 0.5, color);
            Draw::line(p0[0], p0[1] + 1.0, p2[0] - 1.0, p2[1] - 0.5, color);
        }
        Btn::Circle => {
            Draw::circle(cx, cy, r * 0.84, color, false);
            Draw::circle(cx, cy, r * 0.74, color, false);
        }
        Btn::Cross => {
            let d = r * 0.72;
            Draw::line(cx - d, cy - d, cx + d, cy + d, color);
            Draw::line(cx - d + 1.0, cy - d, cx + d + 1.0, cy + d, color);
            Draw::line(cx + d, cy - d, cx - d, cy + d, color);
            Draw::line(cx + d - 1.0, cy - d, cx - d - 1.0, cy + d, color);
        }
        Btn::Square => {
            let d = r * 0.70;
            draw_rect_outline(cx - d, cy - d, d * 2.0, d * 2.0, 1.8, color);
        }
        _ => {}
    }
}

/// Draws a sculpted DualShock 2 D-Pad petal with inward arrowhead and proportional pressure glow.
pub fn draw_dpad_petal(cx: f32, cy: f32, dir: Btn, active: bool, pressure: f32) {
    let p = if pressure > 0.0 {
        pressure
    } else if active {
        1.0
    } else {
        0.0
    };
    let fill = if active {
        rgb(
            (32.0 + p * 44.0) as u8,
            (132.0 + p * 108.0) as u8,
            (188.0 + p * 67.0) as u8,
        )
    } else {
        rgb(24, 30, 44)
    };
    let rim = if active { WHITE } else { rgb(68, 84, 114) };

    let (rx, ry, rw, rh, tip, b0, b1, arrow_tip, a0, a1) = match dir {
        Btn::Up => (
            cx - 8.0, cy - 27.0, 16.0, 16.0,
            [cx, cy - 4.0], [cx - 8.0, cy - 11.0], [cx + 8.0, cy - 11.0],
            [cx, cy - 23.0], [cx - 4.0, cy - 17.0], [cx + 4.0, cy - 17.0],
        ),
        Btn::Down => (
            cx - 8.0, cy + 11.0, 16.0, 16.0,
            [cx, cy + 4.0], [cx - 8.0, cy + 11.0], [cx + 8.0, cy + 11.0],
            [cx, cy + 23.0], [cx - 4.0, cy + 17.0], [cx + 4.0, cy + 17.0],
        ),
        Btn::Left => (
            cx - 27.0, cy - 8.0, 16.0, 16.0,
            [cx - 4.0, cy], [cx - 11.0, cy - 8.0], [cx - 11.0, cy + 8.0],
            [cx - 23.0, cy], [cx - 17.0, cy - 4.0], [cx - 17.0, cy + 4.0],
        ),
        _ => (
            cx + 11.0, cy - 8.0, 16.0, 16.0,
            [cx + 4.0, cy], [cx + 11.0, cy - 8.0], [cx + 11.0, cy + 8.0],
            [cx + 23.0, cy], [cx + 17.0, cy - 4.0], [cx + 17.0, cy + 4.0],
        ),
    };

    if p > 0.05 {
        Draw::rect(rx - 2.0, ry - 2.0, rw + 4.0, rh + 4.0, rgba(64, 212, 255, 0x26));
    }
    Draw::rect(rx, ry, rw, rh, fill);
    Draw::triangle(tip, b0, b1, [fill, fill, fill], BlendMode::Alpha);
    draw_rect_outline(rx, ry, rw, rh, 1.0, rim);
    Draw::line(tip[0], tip[1], b0[0], b0[1], rim);
    Draw::line(tip[0], tip[1], b1[0], b1[1], rim);

    let arrow_col = if active { rgb(12, 24, 38) } else { rgb(90, 108, 138) };
    Draw::triangle(arrow_tip, a0, a1, [arrow_col, arrow_col, arrow_col], BlendMode::Alpha);
}
