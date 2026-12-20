//! Console-ready DualShock 2 menu widgets (`UiMenu`, `UiItem`, `UiEvent`) with auto-repeat and scrolling.

use ps2_io::pad::{PadButtons, PadState};

const REPEAT_DELAY_SECS: f32 = 0.34;
const REPEAT_INTERVAL_SECS: f32 = 0.09;

/// Widget variant displayed inside a [`UiMenu`] row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiItemKind {
    Action,
    Toggle { value: bool },
    Slider { value: i32, min: i32, max: i32, step: i32 },
    Selector { index: usize, options: &'static [&'static str] },
}

/// Single interactive entry inside a [`UiMenu`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiItem {
    pub label: &'static str,
    pub kind: UiItemKind,
}

impl UiItem {
    pub const fn action(label: &'static str) -> Self {
        Self {
            label,
            kind: UiItemKind::Action,
        }
    }

    pub const fn toggle(label: &'static str, value: bool) -> Self {
        Self {
            label,
            kind: UiItemKind::Toggle { value },
        }
    }

    pub const fn slider(label: &'static str, value: i32, min: i32, max: i32, step: i32) -> Self {
        let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
        let clamped = if value < lo {
            lo
        } else if value > hi {
            hi
        } else {
            value
        };
        Self {
            label,
            kind: UiItemKind::Slider {
                value: clamped,
                min: lo,
                max: hi,
                step: if step <= 0 { 1 } else { step },
            },
        }
    }

    pub const fn selector(
        label: &'static str,
        index: usize,
        options: &'static [&'static str],
    ) -> Self {
        let clamped = if options.is_empty() {
            0
        } else if index >= options.len() {
            options.len() - 1
        } else {
            index
        };
        Self {
            label,
            kind: UiItemKind::Selector {
                index: clamped,
                options,
            },
        }
    }

    /// Reads the item's numeric/boolean state as an `i32` (`Toggle`: 0/1, `Slider`: value, `Selector`: index).
    #[inline]
    pub const fn value_i32(&self) -> i32 {
        match self.kind {
            UiItemKind::Action => 0,
            UiItemKind::Toggle { value } => value as i32,
            UiItemKind::Slider { value, .. } => value,
            UiItemKind::Selector { index, .. } => index as i32,
        }
    }
}

/// High-level event produced by [`UiMenu::update`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiEvent {
    None,
    Moved(usize),
    Activated(usize),
    Changed { index: usize, value: i32 },
    Cancelled,
}

/// Zero-allocation scrollable DualShock 2 menu controller supporting actions, toggles, sliders & selectors.
#[derive(Clone, Debug)]
pub struct UiMenu<const N: usize> {
    pub items: [UiItem; N],
    pub selected: usize,
    pub scroll_offset: usize,
    pub max_visible: usize,
    hold_dir: i8,
    hold_timer: f32,
    lr_dir: i8,
    lr_timer: f32,
}

impl<const N: usize> UiMenu<N> {
    pub const fn new(items: [UiItem; N]) -> Self {
        Self {
            items,
            selected: 0,
            scroll_offset: 0,
            max_visible: if N < 8 { N } else { 8 },
            hold_dir: 0,
            hold_timer: 0.0,
            lr_dir: 0,
            lr_timer: 0.0,
        }
    }

    #[inline]
    pub const fn with_max_visible(mut self, max_visible: usize) -> Self {
        self.max_visible = if max_visible == 0 { 1 } else { max_visible };
        self
    }

    #[inline]
    pub fn item(&self, idx: usize) -> Option<&UiItem> {
        self.items.get(idx)
    }

    #[inline]
    pub fn set_selected(&mut self, idx: usize) {
        if N > 0 {
            self.selected = idx.min(N - 1);
            self.sync_scroll();
        }
    }

    #[inline]
    pub fn set_toggle(&mut self, idx: usize, val: bool) {
        if let Some(UiItem {
            kind: UiItemKind::Toggle { value },
            ..
        }) = self.items.get_mut(idx)
        {
            *value = val;
        }
    }

    #[inline]
    pub fn set_slider(&mut self, idx: usize, val: i32) {
        if let Some(UiItem {
            kind:
                UiItemKind::Slider {
                    value, min, max, ..
                },
            ..
        }) = self.items.get_mut(idx)
        {
            let (lo, hi) = if *min <= *max { (*min, *max) } else { (*max, *min) };
            *value = val.clamp(lo, hi);
        }
    }

    #[inline]
    pub fn set_selector(&mut self, idx: usize, opt_idx: usize) {
        if let Some(UiItem {
            kind: UiItemKind::Selector { index, options },
            ..
        }) = self.items.get_mut(idx)
        {
            *index = if options.is_empty() {
                0
            } else {
                opt_idx.min(options.len() - 1)
            };
        }
    }

    fn sync_scroll(&mut self) {
        let vis = self.max_visible.max(1);
        if self.selected < self.scroll_offset {
            self.scroll_offset = self.selected;
        } else if self.selected >= self.scroll_offset + vis {
            self.scroll_offset = self.selected + 1 - vis;
        }
    }

    fn step_repeat(held_dir: i8, cur_dir: &mut i8, timer: &mut f32, dt: f32) -> i8 {
        if held_dir == 0 {
            *cur_dir = 0;
            *timer = 0.0;
            return 0;
        }
        if held_dir != *cur_dir {
            *cur_dir = held_dir;
            *timer = REPEAT_DELAY_SECS;
            return held_dir;
        }
        let dt_safe = if dt.is_finite() { dt.clamp(0.0, 0.25) } else { 0.0 };
        *timer -= dt_safe;
        if *timer <= 0.0 {
            *timer = REPEAT_INTERVAL_SECS;
            return held_dir;
        }
        0
    }

    fn adjust_selected(&mut self, dir: i8) -> Option<i32> {
        let item = self.items.get_mut(self.selected)?;
        match &mut item.kind {
            UiItemKind::Action => None,
            UiItemKind::Toggle { value } => {
                *value = !*value;
                Some(*value as i32)
            }
            UiItemKind::Slider {
                value,
                min,
                max,
                step,
            } => {
                let (lo, hi) = if *min <= *max { (*min, *max) } else { (*max, *min) };
                let delta = i32::from(dir).saturating_mul((*step).max(1));
                let next = value.saturating_add(delta).clamp(lo, hi);
                if next != *value {
                    *value = next;
                    Some(next)
                } else {
                    None
                }
            }
            UiItemKind::Selector { index, options } => {
                if options.is_empty() {
                    return None;
                }
                let len = options.len();
                let cur = (*index).min(len - 1);
                *index = if dir > 0 {
                    (cur + 1) % len
                } else if cur == 0 {
                    len - 1
                } else {
                    cur - 1
                };
                Some(*index as i32)
            }
        }
    }

    /// Processes DualShock 2 D-Pad + Left Stick + Cross/Circle input with auto-repeat and returns a [`UiEvent`].
    pub fn update(&mut self, pad: &PadState, dt: f32) -> UiEvent {
        if N == 0 {
            return UiEvent::None;
        }
        if self.selected >= N {
            self.selected = N - 1;
            self.sync_scroll();
        }
        if pad.just_pressed(PadButtons::CIRCLE) {
            return UiEvent::Cancelled;
        }

        let stick = pad.left_stick();
        let down = pad.is_down(PadButtons::DOWN) || stick[1] > 0.55;
        let up = pad.is_down(PadButtons::UP) || stick[1] < -0.55;
        let v_dir = i8::from(down) - i8::from(up);
        let v_step = Self::step_repeat(v_dir, &mut self.hold_dir, &mut self.hold_timer, dt);
        if v_step != 0 {
            self.lr_dir = 0;
            self.lr_timer = 0.0;
            let next = if v_step > 0 {
                (self.selected + 1) % N
            } else if self.selected == 0 {
                N - 1
            } else {
                self.selected - 1
            };
            if next != self.selected {
                self.selected = next;
                self.sync_scroll();
                return UiEvent::Moved(self.selected);
            }
        }

        let right = pad.is_down(PadButtons::RIGHT) || stick[0] > 0.55;
        let left = pad.is_down(PadButtons::LEFT) || stick[0] < -0.55;
        let h_dir = i8::from(right) - i8::from(left);
        let h_step = Self::step_repeat(h_dir, &mut self.lr_dir, &mut self.lr_timer, dt);
        if h_step != 0 {
            if let Some(val) = self.adjust_selected(h_step) {
                return UiEvent::Changed {
                    index: self.selected,
                    value: val,
                };
            }
        }

        if pad.just_pressed(PadButtons::CROSS) || pad.just_pressed(PadButtons::START) {
            return match self.items[self.selected].kind {
                UiItemKind::Action => UiEvent::Activated(self.selected),
                UiItemKind::Toggle { .. } | UiItemKind::Selector { .. } => {
                    if let Some(val) = self.adjust_selected(1) {
                        UiEvent::Changed {
                            index: self.selected,
                            value: val,
                        }
                    } else {
                        UiEvent::Activated(self.selected)
                    }
                }
                UiItemKind::Slider { .. } => UiEvent::Activated(self.selected),
            };
        }
        UiEvent::None
    }
}
