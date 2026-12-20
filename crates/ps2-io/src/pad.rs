//! DualShock 2 controller bitmasks, raw `padButtonStatus` parser, edge detector, and analog deadzones.
//! Bitmasks verified verbatim against `ps2sdk/ee/rpc/pad/include/libpad.h`.

/// DualShock 2 digital button bitmasks (positive logic after inverting active-low hardware bits).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PadButtons(u16);

impl PadButtons {
    pub const NONE: Self = Self(0x0000);
    pub const SELECT: Self = Self(0x0001);
    pub const L3: Self = Self(0x0002);
    pub const R3: Self = Self(0x0004);
    pub const START: Self = Self(0x0008);
    pub const UP: Self = Self(0x0010);
    pub const RIGHT: Self = Self(0x0020);
    pub const DOWN: Self = Self(0x0040);
    pub const LEFT: Self = Self(0x0080);
    pub const L2: Self = Self(0x0100);
    pub const R2: Self = Self(0x0200);
    pub const L1: Self = Self(0x0400);
    pub const R1: Self = Self(0x0800);
    pub const TRIANGLE: Self = Self(0x1000);
    pub const CIRCLE: Self = Self(0x2000);
    pub const CROSS: Self = Self(0x4000);
    pub const SQUARE: Self = Self(0x8000);

    #[inline]
    pub const fn from_raw_active_low(raw_btns: u16) -> Self {
        Self(!raw_btns)
    }

    #[inline]
    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    #[inline]
    pub const fn bits(self) -> u16 {
        self.0
    }

    #[inline]
    pub const fn contains(self, mask: Self) -> bool {
        (self.0 & mask.0) == mask.0 && mask.0 != 0
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Binary layout matching `ps2sdk` `struct padButtonStatus` (32 bytes, 16-byte DMA aligned).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadStatusRaw {
    pub ok: u8,
    pub mode: u8,
    /// Active-low 16-bit button state (`0` = pressed, `1` = released).
    pub btns: u16,
    pub rjoy_h: u8,
    pub rjoy_v: u8,
    pub ljoy_h: u8,
    pub ljoy_v: u8,
    pub right_p: u8,
    pub left_p: u8,
    pub up_p: u8,
    pub down_p: u8,
    pub triangle_p: u8,
    pub circle_p: u8,
    pub cross_p: u8,
    pub square_p: u8,
    pub l1_p: u8,
    pub r1_p: u8,
    pub l2_p: u8,
    pub r2_p: u8,
    pub reserved: [u8; 12],
}

impl Default for PadStatusRaw {
    fn default() -> Self {
        Self {
            ok: 0,
            mode: 0x79, // DualShock 2 analog + pressure mode
            btns: 0xFFFF,
            rjoy_h: 128,
            rjoy_v: 128,
            ljoy_h: 128,
            ljoy_v: 128,
            right_p: 0,
            left_p: 0,
            up_p: 0,
            down_p: 0,
            triangle_p: 0,
            circle_p: 0,
            cross_p: 0,
            square_p: 0,
            l1_p: 0,
            r1_p: 0,
            l2_p: 0,
            r2_p: 0,
            reserved: [0; 12],
        }
    }
}

/// High-level per-port DualShock 2 state with frame-to-frame edge detection and analog normalization.
#[derive(Clone, Copy, Debug)]
pub struct PadState {
    prev: PadButtons,
    curr: PadButtons,
    prev_left_raw: [u8; 2],
    left_raw: [u8; 2],
    right_raw: [u8; 2],
    deadzone: f32,
    connected: bool,
    rumble_small: bool,
    rumble_large: u8,
    pressures: [u8; 12],
}

impl PadState {
    pub const fn new() -> Self {
        Self {
            prev: PadButtons::NONE,
            curr: PadButtons::NONE,
            prev_left_raw: [128, 128],
            left_raw: [128, 128],
            right_raw: [128, 128],
            deadzone: 0.15,
            connected: false,
            rumble_small: false,
            rumble_large: 0,
            pressures: [0; 12],
        }
    }

    pub fn set_deadzone(&mut self, deadzone: f32) {
        self.deadzone = deadzone.clamp(0.0, 0.9);
    }

    /// Updates state from a fresh `PadStatusRaw` DMA buffer read from `PADMAN`.
    pub fn update_from_raw(&mut self, raw: &PadStatusRaw) {
        self.prev = self.curr;
        self.prev_left_raw = self.left_raw;
        if raw.ok == 0 {
            self.connected = true;
            self.curr = PadButtons::from_raw_active_low(raw.btns);
            self.left_raw = [raw.ljoy_h, raw.ljoy_v];
            self.right_raw = [raw.rjoy_h, raw.rjoy_v];
            self.pressures = [
                raw.right_p,
                raw.left_p,
                raw.up_p,
                raw.down_p,
                raw.triangle_p,
                raw.circle_p,
                raw.cross_p,
                raw.square_p,
                raw.l1_p,
                raw.r1_p,
                raw.l2_p,
                raw.r2_p,
            ];
        } else {
            self.connected = false;
            self.curr = PadButtons::NONE;
            self.left_raw = [128, 128];
            self.right_raw = [128, 128];
            self.pressures = [0; 12];
        }
    }

    /// Direct synthetic update (useful for tests, replays, or menu automation).
    pub fn update_synthetic(&mut self, buttons: PadButtons, left: [u8; 2], right: [u8; 2]) {
        self.prev = self.curr;
        self.prev_left_raw = self.left_raw;
        self.curr = buttons;
        self.left_raw = left;
        self.right_raw = right;
        self.connected = true;
        self.pressures = [0; 12];
    }

    /// DualShock 2 analog button pressure (`0..=255`) for D-pad, face, or shoulder buttons.
    #[inline]
    pub const fn pressure(&self, btn: PadButtons) -> u8 {
        match btn.bits() {
            x if x == PadButtons::RIGHT.bits() => self.pressures[0],
            x if x == PadButtons::LEFT.bits() => self.pressures[1],
            x if x == PadButtons::UP.bits() => self.pressures[2],
            x if x == PadButtons::DOWN.bits() => self.pressures[3],
            x if x == PadButtons::TRIANGLE.bits() => self.pressures[4],
            x if x == PadButtons::CIRCLE.bits() => self.pressures[5],
            x if x == PadButtons::CROSS.bits() => self.pressures[6],
            x if x == PadButtons::SQUARE.bits() => self.pressures[7],
            x if x == PadButtons::L1.bits() => self.pressures[8],
            x if x == PadButtons::R1.bits() => self.pressures[9],
            x if x == PadButtons::L2.bits() => self.pressures[10],
            x if x == PadButtons::R2.bits() => self.pressures[11],
            _ => {
                if self.is_down(btn) {
                    255
                } else {
                    0
                }
            }
        }
    }

    #[inline]
    pub const fn is_connected(&self) -> bool {
        self.connected
    }

    #[inline]
    pub const fn is_down(&self, btn: PadButtons) -> bool {
        self.curr.contains(btn)
    }

    #[inline]
    pub const fn just_pressed(&self, btn: PadButtons) -> bool {
        self.curr.contains(btn) && !self.prev.contains(btn)
    }

    #[inline]
    pub const fn just_released(&self, btn: PadButtons) -> bool {
        !self.curr.contains(btn) && self.prev.contains(btn)
    }

    #[inline]
    pub const fn left_raw(&self) -> [u8; 2] {
        self.left_raw
    }

    #[inline]
    pub const fn right_raw(&self) -> [u8; 2] {
        self.right_raw
    }

    /// Normalized left stick `(x, y)` in `[-1.0, 1.0]` with axial deadzone (`+y` is down matching raw stick).
    #[inline]
    pub fn left_stick(&self) -> [f32; 2] {
        self.left_stick_with_deadzone(self.deadzone)
    }

    /// Normalized left stick `(x, y)` in `[-1.0, 1.0]` with an explicit single-pass axial deadzone.
    #[inline]
    pub fn left_stick_with_deadzone(&self, deadzone: f32) -> [f32; 2] {
        let dz = deadzone.clamp(0.0, 0.9);
        [
            normalize_axis(self.left_raw[0], dz),
            normalize_axis(self.left_raw[1], dz),
        ]
    }

    /// Normalized right stick `(x, y)` in `[-1.0, 1.0]` with axial deadzone.
    #[inline]
    pub fn right_stick(&self) -> [f32; 2] {
        self.right_stick_with_deadzone(self.deadzone)
    }

    /// Normalized right stick `(x, y)` in `[-1.0, 1.0]` with an explicit single-pass axial deadzone.
    #[inline]
    pub fn right_stick_with_deadzone(&self, deadzone: f32) -> [f32; 2] {
        let dz = deadzone.clamp(0.0, 0.9);
        [
            normalize_axis(self.right_raw[0], dz),
            normalize_axis(self.right_raw[1], dz),
        ]
    }

    /// Circular radial-deadzone left stick `(x, y)` clamped to unit circle magnitude `<= 1.0`.
    #[inline]
    pub fn left_stick_radial(&self) -> [f32; 2] {
        normalize_radial(self.left_raw, self.deadzone)
    }

    /// Circular radial-deadzone right stick `(x, y)` clamped to unit circle magnitude `<= 1.0`.
    #[inline]
    pub fn right_stick_radial(&self) -> [f32; 2] {
        normalize_radial(self.right_raw, self.deadzone)
    }

    /// Unified 2D movement vector fusing D-Pad and radial left analog stick (clamped to unit circle).
    pub fn move_2d(&self) -> [f32; 2] {
        let mut x = (if self.is_down(PadButtons::RIGHT) { 1.0 } else { 0.0 })
            - (if self.is_down(PadButtons::LEFT) { 1.0 } else { 0.0 });
        let mut y = (if self.is_down(PadButtons::DOWN) { 1.0 } else { 0.0 })
            - (if self.is_down(PadButtons::UP) { 1.0 } else { 0.0 });
        let stick = self.left_stick_radial();
        x += stick[0];
        y += stick[1];
        let len_sq = x * x + y * y;
        if len_sq > 1.0 {
            let inv = 1.0 / sqrt_approx(len_sq);
            [x * inv, y * inv]
        } else {
            [x, y]
        }
    }

    /// Analog button pressure normalized to `0.0..=1.0` (falls back to `1.0` on digital pads when down).
    #[inline]
    pub fn pressure_f32(&self, btn: PadButtons) -> f32 {
        let raw = self.pressure(btn);
        if raw == 0 && self.is_down(btn) {
            1.0
        } else {
            (raw as f32) / 255.0
        }
    }

    /// Edge-triggered directional check on the left analog stick (`|axis| >= 0.5`).
    pub fn analog_dir_just_pressed(&self, dir: PadButtons) -> bool {
        let cur = normalize_radial(self.left_raw, self.deadzone);
        let prev = normalize_radial(self.prev_left_raw, self.deadzone);
        const TH: f32 = 0.5;
        match dir.bits() {
            x if x == PadButtons::UP.bits() => cur[1] <= -TH && prev[1] > -TH,
            x if x == PadButtons::DOWN.bits() => cur[1] >= TH && prev[1] < TH,
            x if x == PadButtons::LEFT.bits() => cur[0] <= -TH && prev[0] > -TH,
            x if x == PadButtons::RIGHT.bits() => cur[0] >= TH && prev[0] < TH,
            _ => false,
        }
    }

    #[inline]
    pub fn any_pressed(&self, btns: &[PadButtons]) -> bool {
        btns.iter().any(|&b| self.just_pressed(b))
    }

    #[inline]
    pub fn any_down(&self, btns: &[PadButtons]) -> bool {
        btns.iter().any(|&b| self.is_down(b))
    }

    /// Configures DualShock 2 vibration actuators (`small`: 0/1 motor, `large`: 0..=255 heavy motor).
    #[inline]
    pub fn set_rumble(&mut self, small: bool, large: u8) {
        self.rumble_small = small;
        self.rumble_large = large;
    }

    #[inline]
    pub const fn rumble_actuators(&self) -> (bool, u8) {
        (self.rumble_small, self.rumble_large)
    }
}

impl Default for PadState {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn raw_axis_to_unit(raw: u8) -> f32 {
    if raw >= 128 {
        ((raw as f32) - 128.0) / 127.0
    } else {
        ((raw as f32) - 128.0) / 128.0
    }
}

#[inline]
fn normalize_axis(raw: u8, deadzone: f32) -> f32 {
    let clamped = raw_axis_to_unit(raw).clamp(-1.0, 1.0);
    let abs = if clamped < 0.0 { -clamped } else { clamped };
    if abs <= deadzone {
        0.0
    } else {
        let scaled = (abs - deadzone) / (1.0 - deadzone);
        if clamped < 0.0 {
            -scaled
        } else {
            scaled
        }
    }
}

#[inline]
fn sqrt_approx(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    // Pure f32 Newton-Raphson avoids MIPS-II `sqrt.s fd, fs` operand mismatch on Sony R5900 silicon.
    let half = 0.5 * x;
    let mut inv = f32::from_bits(0x5F37_5A86u32.wrapping_sub(x.to_bits() >> 1));
    inv *= 1.5 - half * inv * inv;
    inv *= 1.5 - half * inv * inv;
    inv *= 1.5 - half * inv * inv;
    x * inv
}

fn normalize_radial(raw: [u8; 2], deadzone: f32) -> [f32; 2] {
    let x = raw_axis_to_unit(raw[0]).clamp(-1.0, 1.0);
    let y = raw_axis_to_unit(raw[1]).clamp(-1.0, 1.0);
    let mag = sqrt_approx(x * x + y * y);
    if mag <= deadzone || mag <= 1e-6 {
        return [0.0, 0.0];
    }
    let rescaled = ((mag - deadzone) / (1.0 - deadzone)).clamp(0.0, 1.0);
    let scale = rescaled / mag;
    [x * scale, y * scale]
}
