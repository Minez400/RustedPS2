//! DualShock 2 button presets, analog stick helpers, and menu navigation for `ps2::prelude::*`.

use ps2_io::pad::PadButtons;
use ps2_vu::vec2::Vec2;

use crate::rt;

/// Readable DualShock 2 button enum for [`pad`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Cross,
    Circle,
    Square,
    Triangle,
    Up,
    Down,
    Left,
    Right,
    Start,
    Select,
    L1,
    R1,
    L2,
    R2,
    L3,
    R3,
}

impl Btn {
    #[inline]
    pub const fn mask(self) -> PadButtons {
        match self {
            Self::Cross => PadButtons::CROSS,
            Self::Circle => PadButtons::CIRCLE,
            Self::Square => PadButtons::SQUARE,
            Self::Triangle => PadButtons::TRIANGLE,
            Self::Up => PadButtons::UP,
            Self::Down => PadButtons::DOWN,
            Self::Left => PadButtons::LEFT,
            Self::Right => PadButtons::RIGHT,
            Self::Start => PadButtons::START,
            Self::Select => PadButtons::SELECT,
            Self::L1 => PadButtons::L1,
            Self::R1 => PadButtons::R1,
            Self::L2 => PadButtons::L2,
            Self::R2 => PadButtons::R2,
            Self::L3 => PadButtons::L3,
            Self::R3 => PadButtons::R3,
        }
    }
}

impl From<Btn> for PadButtons {
    #[inline]
    fn from(value: Btn) -> Self {
        value.mask()
    }
}

/// Snapshot handle to DualShock 2 controller port (`0` or `1`).
#[derive(Clone, Copy, Debug)]
pub struct PadHandle {
    port: usize,
}

impl PadHandle {
    #[inline]
    pub fn is_connected(self) -> bool {
        rt::with_app(|app| app.pad(self.port).is_connected())
    }

    #[inline]
    pub fn down(self, btn: impl Into<PadButtons>) -> bool {
        let mask = btn.into();
        rt::with_app(|app| app.pad(self.port).is_down(mask))
    }

    #[inline]
    pub fn just_pressed(self, btn: impl Into<PadButtons>) -> bool {
        let mask = btn.into();
        rt::with_app(|app| app.pad(self.port).just_pressed(mask))
    }

    #[inline]
    pub fn just_released(self, btn: impl Into<PadButtons>) -> bool {
        let mask = btn.into();
        rt::with_app(|app| app.pad(self.port).just_released(mask))
    }

    #[inline]
    pub fn stick_x(self) -> f32 {
        rt::with_app(|app| app.pad(self.port).left_stick()[0])
    }

    #[inline]
    pub fn stick_y(self) -> f32 {
        rt::with_app(|app| app.pad(self.port).left_stick()[1])
    }

    #[inline]
    pub fn left_stick(self) -> [f32; 2] {
        rt::with_app(|app| app.pad(self.port).left_stick())
    }

    #[inline]
    pub fn right_stick(self) -> [f32; 2] {
        rt::with_app(|app| app.pad(self.port).right_stick())
    }

    #[inline]
    pub fn left_stick_deadzone(self, deadzone: f32) -> [f32; 2] {
        rt::with_app(|app| app.pad(self.port).left_stick_with_deadzone(deadzone))
    }

    #[inline]
    pub fn right_stick_deadzone(self, deadzone: f32) -> [f32; 2] {
        rt::with_app(|app| app.pad(self.port).right_stick_with_deadzone(deadzone))
    }

    #[inline]
    pub fn dpad_axis(self) -> [f32; 2] {
        rt::with_app(|app| {
            let p = app.pad(self.port);
            let x = (if p.is_down(PadButtons::RIGHT) { 1.0 } else { 0.0 })
                - (if p.is_down(PadButtons::LEFT) { 1.0 } else { 0.0 });
            let y = (if p.is_down(PadButtons::DOWN) { 1.0 } else { 0.0 })
                - (if p.is_down(PadButtons::UP) { 1.0 } else { 0.0 });
            [x, y]
        })
    }

    #[inline]
    pub fn move_axis(self) -> [f32; 2] {
        rt::with_app(|app| {
            let p = app.pad(self.port);
            let dx = (if p.is_down(PadButtons::RIGHT) { 1.0 } else { 0.0 })
                - (if p.is_down(PadButtons::LEFT) { 1.0 } else { 0.0 });
            let dy = (if p.is_down(PadButtons::DOWN) { 1.0 } else { 0.0 })
                - (if p.is_down(PadButtons::UP) { 1.0 } else { 0.0 });
            let ls = p.left_stick_with_deadzone(0.18);
            [(dx + ls[0]).clamp(-1.0, 1.0), (dy + ls[1]).clamp(-1.0, 1.0)]
        })
    }

    #[inline]
    pub fn rumble(self, small: bool, large: u8) {
        rt::with_app(|app| app.set_rumble(self.port, small, large));
    }

    #[inline]
    pub fn rumble_pulse(self, small: bool, large: u8, duration_secs: f32) {
        rt::with_app(|app| app.set_rumble_pulse(self.port, small, large, duration_secs));
    }

    #[inline]
    pub fn left_stick_radial(self) -> [f32; 2] {
        rt::with_app(|app| app.pad(self.port).left_stick_radial())
    }

    #[inline]
    pub fn right_stick_radial(self) -> [f32; 2] {
        rt::with_app(|app| app.pad(self.port).right_stick_radial())
    }

    #[inline]
    pub fn move_2d(self) -> [f32; 2] {
        rt::with_app(|app| app.pad(self.port).move_2d())
    }

    #[inline]
    pub fn pressure_f32(self, btn: Btn) -> f32 {
        rt::with_app(|app| app.pad(self.port).pressure_f32(btn.mask()))
    }

    #[inline]
    pub fn pressure_u8(self, btn: Btn) -> u8 {
        rt::with_app(|app| app.pad(self.port).pressure(btn.mask()))
    }

    #[inline]
    pub fn left_raw(self) -> [u8; 2] {
        rt::with_app(|app| app.pad(self.port).left_raw())
    }

    #[inline]
    pub fn right_raw(self) -> [u8; 2] {
        rt::with_app(|app| app.pad(self.port).right_raw())
    }

    #[inline]
    pub fn analog_dir_just_pressed(self, dir: Btn) -> bool {
        rt::with_app(|app| app.pad(self.port).analog_dir_just_pressed(dir.mask()))
    }

    #[inline]
    pub fn any_pressed(self, btns: &[Btn]) -> bool {
        rt::with_app(|app| {
            let p = app.pad(self.port);
            btns.iter().any(|&b| p.just_pressed(b.mask()))
        })
    }

    #[inline]
    pub fn any_down(self, btns: &[Btn]) -> bool {
        rt::with_app(|app| {
            let p = app.pad(self.port);
            btns.iter().any(|&b| p.is_down(b.mask()))
        })
    }

    /// Returns `-1.0` when `neg` is held, `+1.0` when `pos` is held, or `0.0` when neither/both.
    #[inline]
    pub fn axis_buttons(self, neg: Btn, pos: Btn) -> f32 {
        rt::with_app(|app| {
            let p = app.pad(self.port);
            (if p.is_down(pos.mask()) { 1.0 } else { 0.0 })
                - (if p.is_down(neg.mask()) { 1.0 } else { 0.0 })
        })
    }

    /// Returns `true` on the rising edge of either D-Pad direction `dir` or the corresponding left-stick tilt.
    #[inline]
    pub fn nav_just_pressed(self, dir: Btn) -> bool {
        let mask = dir.mask();
        rt::with_app(|app| {
            let p = app.pad(self.port);
            p.just_pressed(mask) || p.analog_dir_just_pressed(mask)
        })
    }

    #[inline]
    pub fn left_stick_vec2(self) -> Vec2 {
        let s = self.left_stick();
        Vec2::new(s[0], s[1])
    }

    #[inline]
    pub fn right_stick_vec2(self) -> Vec2 {
        let s = self.right_stick();
        Vec2::new(s[0], s[1])
    }

    #[inline]
    pub fn move_vec2(self) -> Vec2 {
        let s = self.move_axis();
        Vec2::new(s[0], s[1])
    }
}

#[inline]
pub const fn pad(port: usize) -> PadHandle {
    PadHandle { port }
}

/// Feeds DualShock `port` input into a reusable D-Pad menu controller.
#[inline]
pub fn update_menu(menu: &mut ps2_engine::ui::MenuState, port: usize) -> ps2_engine::ui::MenuAction {
    rt::with_app(|app| menu.update(app.pad(port)))
}
