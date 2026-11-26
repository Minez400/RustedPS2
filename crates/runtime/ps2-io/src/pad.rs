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
    left_raw: [u8; 2],
    right_raw: [u8; 2],
    deadzone: f32,
    connected: bool,
    rumble_small: bool,
    rumble_large: u8,
}

impl PadState {
    pub const fn new() -> Self {
        Self {
            prev: PadButtons::NONE,
            curr: PadButtons::NONE,
            left_raw: [128, 128],
            right_raw: [128, 128],
            deadzone: 0.15,
            connected: false,
            rumble_small: false,
            rumble_large: 0,
        }
    }

    pub fn set_deadzone(&mut self, deadzone: f32) {
        self.deadzone = deadzone.clamp(0.0, 0.9);
    }

    /// Updates state from a fresh `PadStatusRaw` DMA buffer read from `PADMAN`.
    pub fn update_from_raw(&mut self, raw: &PadStatusRaw) {
        self.prev = self.curr;
        if raw.ok == 0 {
            self.connected = true;
            self.curr = PadButtons::from_raw_active_low(raw.btns);
            self.left_raw = [raw.ljoy_h, raw.ljoy_v];
            self.right_raw = [raw.rjoy_h, raw.rjoy_v];
        } else {
            self.connected = false;
            self.curr = PadButtons::NONE;
            self.left_raw = [128, 128];
            self.right_raw = [128, 128];
        }
    }

    /// Direct synthetic update (useful for tests, replays, or menu automation).
    pub fn update_synthetic(&mut self, buttons: PadButtons, left: [u8; 2], right: [u8; 2]) {
        self.prev = self.curr;
        self.curr = buttons;
        self.left_raw = left;
        self.right_raw = right;
        self.connected = true;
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

    /// Normalized left stick `(x, y)` in `[-1.0, 1.0]` with axial deadzone (`+y` is down matching raw stick).
    #[inline]
    pub fn left_stick(&self) -> [f32; 2] {
        [
            normalize_axis(self.left_raw[0], self.deadzone),
            normalize_axis(self.left_raw[1], self.deadzone),
        ]
    }

    /// Normalized right stick `(x, y)` in `[-1.0, 1.0]` with axial deadzone.
    #[inline]
    pub fn right_stick(&self) -> [f32; 2] {
        [
            normalize_axis(self.right_raw[0], self.deadzone),
            normalize_axis(self.right_raw[1], self.deadzone),
        ]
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
fn normalize_axis(raw: u8, deadzone: f32) -> f32 {
    let centered = (raw as f32 - 128.0) / 127.0;
    let clamped = centered.clamp(-1.0, 1.0);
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
