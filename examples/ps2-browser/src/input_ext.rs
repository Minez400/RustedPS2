//! Optional USB Keyboard & USB Mouse bridge for `ps2-browser` (coexists cleanly with DualShock 2).

use ps2::input::{MouseButtons, UsbKeyboard, UsbMouse};

use crate::browser::{BrowserState, OverlayMode};

#[derive(Clone, Copy, Default)]
pub struct UsbEvents {
    pub left_click: bool,
    pub right_click: bool,
    pub wheel_scroll: i8,
    pub confirm_osk: bool,
    pub cancel_overlay: bool,
    pub open_url: bool,
    pub reload: bool,
    pub toggle_reader: bool,
}

pub struct UsbInputBridge {
    kbd: Option<UsbKeyboard>,
    mouse_ready: bool,
    prev_buttons: u32,
}

impl UsbInputBridge {
    pub const fn new() -> Self {
        Self {
            kbd: None,
            mouse_ready: false,
            prev_buttons: 0,
        }
    }

    /// Probes optional `usbkbd:dev` and `ps2mouse` IOP drivers safely (no-op if absent).
    pub fn init(&mut self) {
        self.kbd = UsbKeyboard::open();
        self.mouse_ready = UsbMouse::init();
    }

    /// Polls USB mouse pointer/buttons/wheel and USB keyboard keystrokes without blocking.
    pub fn poll(&mut self, st: &mut BrowserState, w: f32, h: f32) -> UsbEvents {
        let mut ev = UsbEvents::default();

        if self.mouse_ready {
            if let Some(m) = UsbMouse::read() {
                if m.x != 0 || m.y != 0 {
                    st.cursor_x = (st.cursor_x + (m.x as f32)).clamp(2.0, w - 4.0);
                    st.cursor_y = (st.cursor_y + (m.y as f32)).clamp(2.0, h - 4.0);
                }
                let left_now = MouseButtons::has(m.buttons, MouseButtons::LEFT);
                let left_prev = MouseButtons::has(self.prev_buttons, MouseButtons::LEFT);
                if left_now && !left_prev {
                    ev.left_click = true;
                }
                let right_now = MouseButtons::has(m.buttons, MouseButtons::RIGHT);
                let right_prev = MouseButtons::has(self.prev_buttons, MouseButtons::RIGHT);
                if right_now && !right_prev {
                    ev.right_click = true;
                }
                ev.wheel_scroll = m.wheel.clamp(-127, 127) as i8;
                self.prev_buttons = m.buttons;
            }
        }

        if let Some(kbd) = self.kbd.as_ref() {
            for _ in 0..8 {
                let Some(ch) = kbd.read_char() else {
                    break;
                };
                match st.overlay {
                    OverlayMode::Osk => match ch {
                        0x08 | 0x7F => st.osk_pop_char(),
                        b'\r' | b'\n' => {
                            ev.confirm_osk = true;
                            break;
                        }
                        0x1B => {
                            ev.cancel_overlay = true;
                            break;
                        }
                        0x20..=0x7E if st.osk_len < st.osk_buf.len() => {
                            st.osk_buf[st.osk_len] = ch;
                            st.osk_len += 1;
                        }
                        _ => {}
                    },
                    OverlayMode::Menu | OverlayMode::Bookmarks => {
                        if ch == 0x1B {
                            ev.cancel_overlay = true;
                            break;
                        }
                    }
                    OverlayMode::None => match ch {
                        b'/' | 0x0C => ev.open_url = true, // '/' or Ctrl+L
                        b'r' | b'R' => ev.reload = true,
                        b'l' | b'L' => ev.toggle_reader = true,
                        _ => {}
                    },
                }
            }
        }

        ev
    }
}
