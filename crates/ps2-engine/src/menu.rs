//! Reusable D-Pad menu navigation controller for PS2 pause menus and homebrew apps.

use ps2_io::pad::{PadButtons, PadState};

/// D-Pad menu navigation action returned by `MenuState::update`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    None,
    Moved(usize),
    Confirmed(usize),
    Cancelled,
}

/// Reusable D-Pad menu controller for PS2 pause menus and homebrew apps.
#[derive(Clone, Copy, Debug)]
pub struct MenuState {
    selected: usize,
    item_count: usize,
}

impl MenuState {
    pub const fn new(item_count: usize) -> Self {
        Self {
            selected: 0,
            item_count,
        }
    }

    #[inline]
    pub const fn selected(&self) -> usize {
        self.selected
    }

    #[inline]
    pub const fn item_count(&self) -> usize {
        self.item_count
    }

    #[inline]
    pub fn set_selected(&mut self, idx: usize) {
        if self.item_count == 0 {
            self.selected = 0;
        } else {
            self.selected = idx.min(self.item_count - 1);
        }
    }

    #[inline]
    pub fn set_item_count(&mut self, count: usize) {
        self.item_count = count;
        if count == 0 {
            self.selected = 0;
        } else if self.selected >= count {
            self.selected = count - 1;
        }
    }

    pub fn update(&mut self, pad: &PadState) -> MenuAction {
        if self.item_count == 0 {
            return MenuAction::None;
        }
        if pad.just_pressed(PadButtons::DOWN) {
            self.selected = (self.selected + 1) % self.item_count;
            return MenuAction::Moved(self.selected);
        }
        if pad.just_pressed(PadButtons::UP) {
            self.selected = if self.selected == 0 {
                self.item_count - 1
            } else {
                self.selected - 1
            };
            return MenuAction::Moved(self.selected);
        }
        if pad.just_pressed(PadButtons::CROSS) || pad.just_pressed(PadButtons::START) {
            return MenuAction::Confirmed(self.selected);
        }
        if pad.just_pressed(PadButtons::CIRCLE) {
            return MenuAction::Cancelled;
        }
        MenuAction::None
    }
}
