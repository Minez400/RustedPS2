#![no_std]
#![no_main]

mod ui_diagram;
mod ui_scopes;
mod ui_shapes;
mod ui_telemetry;

use ps2::draw::Draw;
use ps2::prelude::*;
use ps2::screen::Screen;

use ui_scopes::StickTracker;

pub const ALL_BUTTONS: [(Btn, &str); 16] = [
    (Btn::Up, "UP"),
    (Btn::Down, "DN"),
    (Btn::Left, "LT"),
    (Btn::Right, "RT"),
    (Btn::Cross, "X"),
    (Btn::Circle, "O"),
    (Btn::Square, "[]"),
    (Btn::Triangle, "/\\"),
    (Btn::L1, "L1"),
    (Btn::L2, "L2"),
    (Btn::R1, "R1"),
    (Btn::R2, "R2"),
    (Btn::L3, "L3"),
    (Btn::R3, "R3"),
    (Btn::Select, "SEL"),
    (Btn::Start, "STA"),
];

pub struct PadTestState {
    pub active_port: usize,
    pub tested_mask: [u16; 2],
    pub small_motor: bool,
    pub large_motor: u8,
    pub reset_latch: [bool; 2],
    pub left_trackers: [StickTracker; 2],
    pub right_trackers: [StickTracker; 2],
}

impl PadTestState {
    const fn new() -> Self {
        Self {
            active_port: 0,
            tested_mask: [0, 0],
            small_motor: false,
            large_motor: 0,
            reset_latch: [false, false],
            left_trackers: [StickTracker::new(), StickTracker::new()],
            right_trackers: [StickTracker::new(), StickTracker::new()],
        }
    }

    pub fn tested_count(&self) -> u32 {
        self.tested_mask[self.active_port].count_ones()
    }

    pub fn is_tested(&self, idx: usize) -> bool {
        (self.tested_mask[self.active_port] & (1u16 << idx)) != 0
    }
}

#[ps2::main(resolution = "640x448", depth = 32)]
fn main() {
    Screen::set_dither(false);
    Screen::clear(rgb(8, 12, 24));

    let mut st = PadTestState::new();

    while next_frame() {
        // Poll Select + L3 on BOTH ports so switching to an empty Port 2 never soft-locks the app.
        let p0 = pad(0);
        let p1 = pad(1);
        let switch_req = (p0.down(Btn::Select) && p0.just_pressed(Btn::L3))
            || (p1.down(Btn::Select) && p1.just_pressed(Btn::L3));
        if switch_req {
            pad(st.active_port).rumble(false, 0);
            st.active_port ^= 1;
        }

        let p = pad(st.active_port);
        if p.down(Btn::Select) && p.just_pressed(Btn::R3) {
            st.tested_mask[st.active_port] = 0;
            st.left_trackers[st.active_port].reset();
            st.right_trackers[st.active_port].reset();
            st.reset_latch[st.active_port] = true;
        }
        if st.reset_latch[st.active_port] && !p.down(Btn::Select) && !p.down(Btn::R3) {
            st.reset_latch[st.active_port] = false;
        }

        // Update 32-sector polar circularity & trail trackers for both analog sticks
        let l_raw = p.left_raw();
        let r_raw = p.right_raw();
        if p.is_connected() {
            st.left_trackers[st.active_port].update(l_raw);
            st.right_trackers[st.active_port].update(r_raw);
        }

        // Record every pressed button into the 16-bit checklist (suppressed while reset combo is held).
        if !st.reset_latch[st.active_port] {
            for (i, &(btn, _)) in ALL_BUTTONS.iter().enumerate() {
                if p.down(btn) {
                    st.tested_mask[st.active_port] |= 1u16 << i;
                }
            }
        }

        // Live dual-actuator rumble test: L2 drives large motor proportionally, R2 drives small motor.
        let l2_p = p.pressure_f32(Btn::L2);
        st.large_motor = if p.down(Btn::L2) {
            if l2_p > 0.05 {
                (l2_p * 255.0).clamp(64.0, 255.0) as u8
            } else {
                220
            }
        } else {
            0
        };
        st.small_motor = p.down(Btn::R2);
        p.rumble(st.small_motor, st.large_motor);

        let (sw, sh) = screen_size();
        let w = sw as f32;
        let h = sh as f32;

        // PlayStation 2 midnight-sapphire studio backdrop
        Draw::rect_gradient(0.0, 0.0, w, h, rgb(7, 11, 22), rgb(14, 23, 42));

        draw_header(&st, p, w);

        // Middle diagnostic row: Left Stick Scope | DualShock 2 Hero | Right Stick Scope
        let mid_y = 40.0;
        let mid_h = 252.0;
        let scope_w = 152.0;
        ui_scopes::draw_stick_scope(
            &st.left_trackers[st.active_port],
            "ANALOGICO ESQ",
            "L3",
            l_raw,
            p.left_stick(),
            p.down(Btn::L3),
            12.0,
            mid_y,
            scope_w,
            mid_h,
        );
        ui_diagram::draw_controller_diagram(
            &st,
            p,
            12.0 + scope_w + 4.0,
            mid_y,
            w - (scope_w * 2.0 + 32.0),
            mid_h,
            elapsed_secs(),
        );
        ui_scopes::draw_stick_scope(
            &st.right_trackers[st.active_port],
            "ANALOGICO DIR",
            "R3",
            r_raw,
            p.right_stick(),
            p.down(Btn::R3),
            w - 12.0 - scope_w,
            mid_y,
            scope_w,
            mid_h,
        );

        // Bottom telemetry dock: 12-Button Pressure Matrix + Rumble & 16/16 Checklist
        ui_telemetry::draw_telemetry_panel(&st, p, 12.0, 298.0, w - 24.0, h - 326.0);
        draw_footer(w, h);
    }
}

fn draw_header(st: &PadTestState, p: PadHandle, w: f32) {
    ui_shapes::draw_glass_card(12.0, 6.0, w - 24.0, 28.0, CYAN);
    text_shadow!(
        22.0,
        16.0,
        WHITE,
        "DUALSHOCK 2 DIAGNOSTIC  |  PORTA {}",
        st.active_port + 1
    );

    let ok = p.is_connected();
    ui_shapes::draw_pill(
        252.0,
        12.0,
        88.0,
        16.0,
        if ok { rgb(20, 74, 48) } else { rgb(78, 26, 32) },
    );
    text_center!(
        296.0,
        16.0,
        1.0,
        if ok { GREEN } else { RED },
        "{}",
        if ok { "CONECTADO" } else { "DESCONECT." }
    );

    let done = st.tested_count();
    let badge_col = if done == 16 { GREEN } else { CYAN };
    ui_shapes::draw_pill(348.0, 12.0, 62.0, 16.0, rgb(22, 34, 56));
    text_center!(379.0, 16.0, 1.0, badge_col, "{}/16 OK", done);

    let p0_ok = pad(0).is_connected();
    let p1_ok = pad(1).is_connected();
    let p0_bg = if st.active_port == 0 {
        rgb(32, 98, 178)
    } else if p0_ok {
        rgb(24, 68, 48)
    } else {
        rgb(30, 36, 52)
    };
    let p1_bg = if st.active_port == 1 {
        rgb(32, 98, 178)
    } else if p1_ok {
        rgb(24, 68, 48)
    } else {
        rgb(30, 36, 52)
    };
    ui_shapes::draw_pill(w - 168.0, 12.0, 38.0, 16.0, p0_bg);
    text_center!(w - 149.0, 16.0, 1.0, if st.active_port == 0 { WHITE } else { GRAY }, "P1");
    ui_shapes::draw_pill(w - 124.0, 12.0, 38.0, 16.0, p1_bg);
    text_center!(w - 105.0, 16.0, 1.0, if st.active_port == 1 { WHITE } else { GRAY }, "P2");
    text_right!(w - 20.0, 16.0, CYAN, "{:.0} FPS", fps());
}

fn draw_footer(w: f32, h: f32) {
    draw_rect(0.0, h - 22.0, w, 22.0, rgba(8, 12, 20, 0x74));
    text!(
        14.0,
        h - 15.0,
        YELLOW,
        "[L2] Motor Grande   [R2] Motor Peq   [Sel+L3] Trocar Porta   [Sel+R3] Zerar Lista + Circularidade"
    );
}
