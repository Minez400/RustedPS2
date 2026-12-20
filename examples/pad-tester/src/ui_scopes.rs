//! Precision Analog Stick Radar Scopes: 32-sector polar circularity trace, motion trail, raw bytes & drift.

use core::f32::consts::TAU;

use ps2::draw::Draw;
use ps2::prelude::*;

use crate::ui_shapes::{draw_glass_card, draw_pill};

pub const CIRC_SECTORS: usize = 32;
pub const TRAIL_LEN: usize = 10;

#[derive(Clone, Copy)]
pub struct StickTracker {
    /// Peak radial reach recorded in each of the 32 angular sectors (`0.0..=1.42`).
    pub max_radius: [f32; CIRC_SECTORS],
    pub trail: [[f32; 2]; TRAIL_LEN],
    pub trail_head: usize,
}

impl StickTracker {
    pub const fn new() -> Self {
        Self {
            max_radius: [0.0; CIRC_SECTORS],
            trail: [[0.0; 2]; TRAIL_LEN],
            trail_head: 0,
        }
    }

    pub fn reset(&mut self) {
        self.max_radius = [0.0; CIRC_SECTORS];
        self.trail = [[0.0; 2]; TRAIL_LEN];
        self.trail_head = 0;
    }

    pub fn update(&mut self, raw: [u8; 2]) {
        let nx = ((raw[0] as f32) - 127.5) / 127.5;
        let ny = ((raw[1] as f32) - 127.5) / 127.5;
        self.trail[self.trail_head] = [nx, ny];
        self.trail_head = (self.trail_head + 1) % TRAIL_LEN;

        let mag = sqrt_f32(nx * nx + ny * ny);
        if mag > 0.25 {
            let ang = atan2_approx(ny, nx);
            let norm = if ang < 0.0 { ang + TAU } else { ang };
            let sector = ((norm / TAU) * (CIRC_SECTORS as f32)) as usize % CIRC_SECTORS;
            if mag > self.max_radius[sector] {
                self.max_radius[sector] = mag.min(1.42);
            }
        }
    }

    /// Returns `(swept_sectors, avg_circularity_error_pct)` when user sweeps stick around the rim.
    pub fn circularity_stats(&self) -> (usize, f32) {
        let mut count = 0usize;
        let mut err_sum = 0.0f32;
        for &r in &self.max_radius {
            if r > 0.55 {
                let d = r - 1.0;
                err_sum += if d < 0.0 { -d } else { d };
                count += 1;
            }
        }
        if count == 0 {
            (0, 0.0)
        } else {
            (count, (err_sum / (count as f32)) * 100.0)
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_stick_scope(
    tracker: &StickTracker,
    title: &str,
    click_lbl: &str,
    raw: [u8; 2],
    norm_dz: [f32; 2],
    click: bool,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) {
    draw_glass_card(x, y, w, h, if click { YELLOW } else { CYAN });
    text_center!(x + w * 0.5, y + 9.0, 1.0, CYAN, "{}", title);

    let cx = x + w * 0.5;
    let cy = y + 78.0;
    let r = 46.0f32;

    // Radar background + grid + 15% deadzone ring
    Draw::circle(cx, cy, r + 2.0, rgb(42, 62, 94), false);
    Draw::circle(cx, cy, r, rgb(10, 14, 24), true);
    Draw::line(cx - r, cy, cx + r, cy, rgb(28, 42, 66));
    Draw::line(cx, cy - r, cx, cy + r, rgb(28, 42, 66));
    Draw::circle(cx, cy, r * 0.16, rgb(56, 78, 114), false);
    Draw::circle(cx, cy, r * 0.5, rgb(24, 36, 56), false);
    Draw::circle(cx, cy, r, if click { YELLOW } else { rgb(66, 96, 142) }, false);

    // Live 32-sector polar circularity trace polygon (Gamepad Tester style!)
    for i in 0..CIRC_SECTORS {
        let r0 = tracker.max_radius[i];
        if r0 <= 0.25 {
            continue;
        }
        let a0 = (i as f32) * (TAU / (CIRC_SECTORS as f32));
        let p0x = cx + cos(a0) * (r0.min(1.12) * r);
        let p0y = cy + sin(a0) * (r0.min(1.12) * r);

        let next = (i + 1) % CIRC_SECTORS;
        let r1 = tracker.max_radius[next];
        if r1 > 0.25 {
            let a1 = (next as f32) * (TAU / (CIRC_SECTORS as f32));
            let p1x = cx + cos(a1) * (r1.min(1.12) * r);
            let p1y = cy + sin(a1) * (r1.min(1.12) * r);
            let seg_col = if r0 > 1.08 { ORANGE } else { rgb(42, 224, 148) };
            Draw::line(p0x, p0y, p1x, p1y, seg_col);
        } else {
            Draw::circle(p0x, p0y, 1.5, rgb(42, 224, 148), true);
        }
    }

    // Motion history trail
    for k in 1..TRAIL_LEN {
        let idx_prev = (tracker.trail_head + k - 1) % TRAIL_LEN;
        let idx_cur = (tracker.trail_head + k) % TRAIL_LEN;
        let a = tracker.trail[idx_prev];
        let b = tracker.trail[idx_cur];
        let alpha = ((k as u32 * 0x55) / (TRAIL_LEN as u32)) as u8;
        Draw::line(
            cx + a[0].clamp(-1.05, 1.05) * r,
            cy + a[1].clamp(-1.05, 1.05) * r,
            cx + b[0].clamp(-1.05, 1.05) * r,
            cy + b[1].clamp(-1.05, 1.05) * r,
            rgba(72, 206, 255, alpha),
        );
    }

    // Live raw stick dot + vector from center
    let raw_nx = ((raw[0] as f32) - 127.5) / 127.5;
    let raw_ny = ((raw[1] as f32) - 127.5) / 127.5;
    let px = cx + raw_nx.clamp(-1.05, 1.05) * r;
    let py = cy + raw_ny.clamp(-1.05, 1.05) * r;
    Draw::line(cx, cy, px, py, CYAN);
    Draw::circle(px, py, 4.5, if click { YELLOW } else { WHITE }, true);
    Draw::circle(px, py, 2.5, if click { ORANGE } else { rgb(32, 160, 255) }, true);

    // Numeric raw & normalized telemetry below scope
    let ty = y + 136.0;
    text!(x + 10.0, ty, rgb(148, 174, 212), "RAW:");
    text_right!(x + w - 10.0, ty, WHITE, "{:3},{:3}", raw[0], raw[1]);

    text!(x + 10.0, ty + 16.0, rgb(148, 174, 212), "EIXO:");
    text_right!(x + w - 10.0, ty + 16.0, CYAN, "{:+.2},{:+.2}", norm_dz[0], norm_dz[1]);

    let (swept, err_pct) = tracker.circularity_stats();
    text!(x + 10.0, ty + 32.0, rgb(148, 174, 212), "CIRC:");
    if swept >= 12 {
        let ecol = if err_pct <= 10.0 { GREEN } else if err_pct <= 18.0 { YELLOW } else { ORANGE };
        text_right!(x + w - 10.0, ty + 32.0, ecol, "{:.1}% ({}/32)", err_pct, swept);
    } else {
        text_right!(x + w - 10.0, ty + 32.0, GRAY, "Gire 360");
    }

    // Drift health check (resting deviation from 128 when within 28 raw units)
    let dx = (raw[0] as i32 - 128).abs();
    let dy = (raw[1] as i32 - 128).abs();
    let max_dev = dx.max(dy);
    let (drift_lbl, drift_col) = if max_dev <= 10 {
        ("CENTRO OK", GREEN)
    } else if max_dev <= 28 {
        ("DRIFT!", ORANGE)
    } else {
        ("EM USO", CYAN)
    };
    text!(x + 10.0, ty + 48.0, rgb(148, 174, 212), "STAT:");
    text_right!(x + w - 10.0, ty + 48.0, drift_col, "{}", drift_lbl);

    // L3 / R3 click pill
    let py_btn = y + h - 26.0;
    draw_pill(
        x + 16.0,
        py_btn,
        w - 32.0,
        17.0,
        if click { YELLOW } else { rgb(24, 34, 52) },
    );
    text_center!(
        x + w * 0.5,
        py_btn + 5.0,
        1.0,
        if click { BLACK } else { GRAY },
        "{} {}",
        click_lbl,
        if click { "CLICADO" } else { "SOLTO" }
    );
}

#[inline]
fn sqrt_f32(x: f32) -> f32 {
    ps2::raw::vu::trig::sqrt_f32(x)
}

/// Fast `#![no_std]` `atan2(y, x)` approximation accurate to `< 0.005 rad` (plenty for 32 sectors).
fn atan2_approx(y: f32, x: f32) -> f32 {
    const PI: f32 = core::f32::consts::PI;
    const HALF_PI: f32 = core::f32::consts::FRAC_PI_2;
    if x == 0.0 {
        return if y > 0.0 { HALF_PI } else if y < 0.0 { -HALF_PI } else { 0.0 };
    }
    let ax = if x < 0.0 { -x } else { x };
    let ay = if y < 0.0 { -y } else { y };
    let (a, swap) = if ay <= ax { (ay / ax, false) } else { (ax / ay, true) };
    let s = a * a;
    let mut r = ((-0.046_496_474 * s + 0.159_314_22) * s - 0.327_622_76) * s * a + a;
    if swap {
        r = HALF_PI - r;
    }
    if x < 0.0 {
        r = PI - r;
    }
    if y < 0.0 {
        -r
    } else {
        r
    }
}
