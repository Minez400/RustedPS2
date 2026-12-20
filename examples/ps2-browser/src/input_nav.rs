//! DualShock 2 + USB input handlers for video cinema, pointer clicks, D-Pad, menus, bookmarks, and OSK.

use ps2::prelude::*;

use crate::browser::{BrowserState, OverlayMode, OSK_COLS, OSK_KEYS, OSK_KEYS_SHIFT, OSK_ROWS};
use crate::input_ext::UsbEvents;
use crate::pages::{BOOKMARKS, OSK_SHORTCUTS, SPEED_DIAL};
use crate::ui_layout::{doc_line_rect, speed_dial_tile_rect, HitTarget};
use crate::ui_overlays::MENU_ITEMS;

/// Handles full-screen `R2VS` Cinema Video Player controls. Returns `true` if the player exited.
pub fn handle_video_input(
    st: &mut BrowserState,
    p: PadHandle,
    usb_ev: UsbEvents,
    max_cols: usize,
) -> bool {
    if p.just_pressed(Btn::Circle) || usb_ev.cancel_overlay || usb_ev.right_click {
        st.video.stop();
        st.go_back(max_cols);
        return true;
    }
    if p.just_pressed(Btn::Cross) || p.just_pressed(Btn::Start) || usb_ev.left_click {
        st.video.toggle_pause();
    }
    if p.just_pressed(Btn::Left) {
        st.video.seek_relative(-15);
    } else if p.just_pressed(Btn::Right) {
        st.video.seek_relative(15);
    } else if p.just_pressed(Btn::L1) {
        st.video.seek_relative(-60);
    } else if p.just_pressed(Btn::R1) {
        st.video.seek_relative(60);
    }
    if p.just_pressed(Btn::Up) {
        st.video.adjust_volume(10);
    } else if p.just_pressed(Btn::Down) {
        st.video.adjust_volume(-10);
    }
    if p.just_pressed(Btn::Square) {
        st.video.cycle_quality();
    }
    if p.just_pressed(Btn::Triangle) {
        st.video.show_hud = !st.video.show_hud;
        st.video.hud_timer = 4.5;
    }
    false
}

pub fn dispatch_click(st: &mut BrowserState, hover: HitTarget, max_cols: usize) {
    match hover {
        HitTarget::Tab(idx) => st.switch_tab(idx),
        HitTarget::CloseTab(idx) => st.close_tab(idx),
        HitTarget::NewTab => st.new_tab(max_cols),
        HitTarget::NetBadge => {
            st.start_network_background();
            st.queue_navigate("about:network", true, max_cols);
        }
        HitTarget::Back => st.go_back(max_cols),
        HitTarget::Forward => st.go_forward(max_cols),
        HitTarget::Reload => st.reload_current(max_cols),
        HitTarget::Home => st.queue_navigate("about:home", true, max_cols),
        HitTarget::UrlBar | HitTarget::SpeedDialSearch => st.open_url_osk(),
        HitTarget::Bookmarks => st.overlay = OverlayMode::Bookmarks,
        HitTarget::ToggleTheme => {
            st.light_page_theme = !st.light_page_theme;
            st.save_current_config();
        }
        HitTarget::MenuButton => {
            st.menu_cursor = 0;
            st.overlay = OverlayMode::Menu;
        }
        HitTarget::SpeedDialTile(i) => {
            if let Some(tile) = SPEED_DIAL.get(i) {
                st.queue_navigate(tile.url, true, max_cols);
            }
        }
        HitTarget::SpeedDialNetGuide => st.queue_navigate("about:network", true, max_cols),
        HitTarget::SpeedDialHelp => st.queue_navigate("about:help", true, max_cols),
        HitTarget::DocLink(lk) => st.open_link_index(lk, max_cols),
        HitTarget::FormInput(inp_idx) => st.open_form_input(inp_idx),
        HitTarget::FormSubmit(inp_idx) => {
            let form_idx = st
                .active()
                .doc
                .inputs
                .get(inp_idx)
                .map(|i| usize::from(i.form_idx));
            if let Some(fi) = form_idx {
                st.submit_form(fi, max_cols);
            }
        }
        HitTarget::None => {
            // Fallback: pressing X while not pointing at chrome still opens focused link / tile.
            if st.active().is_home_speed_dial() {
                if let Some(tile) = SPEED_DIAL.get(st.speed_dial_cursor) {
                    st.queue_navigate(tile.url, true, max_cols);
                }
            } else {
                let lk = st.active().selected_link;
                st.open_link_index(lk, max_cols);
            }
        }
    }
}

pub fn handle_speed_dial_dpad(st: &mut BrowserState, p: PadHandle, w: f32) {
    let mut moved = false;
    if p.just_pressed(Btn::Left) {
        st.speed_dial_cursor = (st.speed_dial_cursor + SPEED_DIAL.len() - 1) % SPEED_DIAL.len();
        moved = true;
    } else if p.just_pressed(Btn::Right) {
        st.speed_dial_cursor = (st.speed_dial_cursor + 1) % SPEED_DIAL.len();
        moved = true;
    } else if p.just_pressed(Btn::Up) {
        st.speed_dial_cursor = (st.speed_dial_cursor + SPEED_DIAL.len() - 3) % SPEED_DIAL.len();
        moved = true;
    } else if p.just_pressed(Btn::Down) {
        st.speed_dial_cursor = (st.speed_dial_cursor + 3) % SPEED_DIAL.len();
        moved = true;
    }
    if moved {
        let (cx, cy) = speed_dial_tile_rect(st.speed_dial_cursor, w).center();
        st.cursor_x = cx;
        st.cursor_y = cy;
    }
}

pub fn handle_doc_dpad(st: &mut BrowserState, p: PadHandle, w: f32, vis: usize) {
    let tab = st.active_mut();
    if p.just_pressed(Btn::Up) && tab.scroll > 0 {
        tab.scroll -= 1;
    } else if p.just_pressed(Btn::Down) && tab.scroll + vis < tab.doc.line_count {
        tab.scroll += 1;
    } else if tab.doc.link_count > 0 && (p.just_pressed(Btn::Left) || p.just_pressed(Btn::Right)) {
        if p.just_pressed(Btn::Left) {
            tab.selected_link = (tab.selected_link + tab.doc.link_count - 1) % tab.doc.link_count;
        } else {
            tab.selected_link = (tab.selected_link + 1) % tab.doc.link_count;
        }
        let line = tab.doc.links[tab.selected_link].line_idx as usize;
        if line < tab.scroll {
            tab.scroll = line;
        } else if line >= tab.scroll + vis {
            tab.scroll = line + 1 - vis;
        }
        let row = line.saturating_sub(tab.scroll);
        let lr = doc_line_rect(row, w);
        st.cursor_x = lr.x + 48.0;
        st.cursor_y = lr.y + lr.h * 0.5;
    }
}

pub fn apply_scroll_accum(st: &mut BrowserState, accum: &mut f32, vis: usize) {
    let tab = st.active_mut();
    while *accum >= 1.0 {
        if tab.scroll + vis < tab.doc.line_count {
            tab.scroll += 1;
        }
        *accum -= 1.0;
    }
    while *accum <= -1.0 {
        if tab.scroll > 0 {
            tab.scroll -= 1;
        }
        *accum += 1.0;
    }
}

pub fn handle_menu_input(st: &mut BrowserState, p: PadHandle, max_cols: usize) {
    let n = MENU_ITEMS.len();
    if p.just_pressed(Btn::Up) {
        st.menu_cursor = (st.menu_cursor + n - 1) % n;
    } else if p.just_pressed(Btn::Down) {
        st.menu_cursor = (st.menu_cursor + 1) % n;
    } else if p.just_pressed(Btn::Circle) || p.just_pressed(Btn::Triangle) {
        st.overlay = OverlayMode::None;
    } else if p.just_pressed(Btn::Cross) {
        let sel = st.menu_cursor;
        st.overlay = OverlayMode::None;
        match sel {
            0 => st.open_url_osk(),
            1 => st.new_tab(max_cols),
            2 => st.close_tab(st.active_tab),
            3 => st.overlay = OverlayMode::Bookmarks,
            4 => {
                st.light_page_theme = !st.light_page_theme;
                st.save_current_config();
            }
            5 => {
                st.reader_mode = !st.reader_mode;
                st.save_current_config();
                if !st.active().is_home_speed_dial() {
                    st.reload_current(max_cols);
                }
            }
            6 => {
                st.load_images = !st.load_images;
                st.save_current_config();
                if !st.load_images {
                    let slot = st.active_slot();
                    st.images.release_if_owner(slot);
                } else if !st.active().is_home_speed_dial() {
                    st.reload_current(max_cols);
                }
            }
            7 => st.reload_current(max_cols),
            8 => {
                st.start_network_background();
                st.active_mut().set_status("Reconectando adaptador DEV9 / DHCP...");
            }
            9 => st.queue_navigate("about:network", true, max_cols),
            _ => {}
        }
    }
}

pub fn handle_bookmarks_input(st: &mut BrowserState, p: PadHandle, max_cols: usize) {
    let n = BOOKMARKS.len();
    if p.just_pressed(Btn::Up) {
        st.bookmark_cursor = (st.bookmark_cursor + n - 1) % n;
    } else if p.just_pressed(Btn::Down) {
        st.bookmark_cursor = (st.bookmark_cursor + 1) % n;
    } else if p.just_pressed(Btn::Circle) || p.just_pressed(Btn::Select) {
        st.overlay = OverlayMode::None;
    } else if p.just_pressed(Btn::Cross) {
        let target = BOOKMARKS[st.bookmark_cursor].1;
        st.overlay = OverlayMode::None;
        st.queue_navigate(target, true, max_cols);
    }
}

pub fn handle_osk_input(st: &mut BrowserState, p: PadHandle, max_cols: usize) {
    if let Some(si) = st.osk_shortcut_idx {
        let n = OSK_SHORTCUTS.len();
        if p.just_pressed(Btn::Left) {
            st.osk_shortcut_idx = Some((si + n - 1) % n);
        } else if p.just_pressed(Btn::Right) {
            st.osk_shortcut_idx = Some((si + 1) % n);
        } else if p.just_pressed(Btn::Down) {
            st.osk_shortcut_idx = None;
            st.osk_row = 0;
        } else if p.just_pressed(Btn::Up) {
            st.osk_shortcut_idx = None;
            st.osk_row = OSK_ROWS - 1;
        } else if p.just_pressed(Btn::Cross) {
            let val = OSK_SHORTCUTS[si].1;
            if val.is_empty() {
                st.osk_len = 0;
            } else {
                st.osk_push_str(val);
            }
        }
    } else if p.just_pressed(Btn::Up) {
        if st.osk_row == 0 {
            st.osk_shortcut_idx = Some((st.osk_col / 2).min(OSK_SHORTCUTS.len() - 1));
        } else {
            st.osk_row -= 1;
        }
    } else if p.just_pressed(Btn::Down) {
        if st.osk_row + 1 >= OSK_ROWS {
            st.osk_shortcut_idx = Some((st.osk_col / 2).min(OSK_SHORTCUTS.len() - 1));
        } else {
            st.osk_row += 1;
        }
    } else if p.just_pressed(Btn::Left) {
        st.osk_col = (st.osk_col + OSK_COLS - 1) % OSK_COLS;
    } else if p.just_pressed(Btn::Right) {
        st.osk_col = (st.osk_col + 1) % OSK_COLS;
    } else if p.just_pressed(Btn::Cross) {
        let keys = if st.osk_shift { &OSK_KEYS_SHIFT } else { &OSK_KEYS };
        match keys[st.osk_row][st.osk_col] {
            b'\x08' => st.osk_pop_char(),
            b'\x0D' => confirm_osk(st, max_cols),
            b'\x1B' => {
                st.editing_input = None;
                st.overlay = OverlayMode::None;
            }
            ch => {
                if st.osk_len < st.osk_buf.len() {
                    st.osk_buf[st.osk_len] = ch;
                    st.osk_len += 1;
                }
            }
        }
    }

    if p.just_pressed(Btn::L1) || p.just_pressed(Btn::R1) {
        st.osk_shift = !st.osk_shift;
    } else if p.just_pressed(Btn::Square) {
        st.osk_pop_char();
    } else if p.just_pressed(Btn::Circle) {
        st.editing_input = None;
        st.overlay = OverlayMode::None;
    } else if p.just_pressed(Btn::Start) {
        confirm_osk(st, max_cols);
    }
}

pub fn confirm_osk(st: &mut BrowserState, max_cols: usize) {
    st.overlay = OverlayMode::None;
    let mut copy = [0u8; 192];
    let n = st.osk_len;
    copy[..n].copy_from_slice(&st.osk_buf[..n]);
    let Ok(val) = core::str::from_utf8(&copy[..n]) else {
        st.editing_input = None;
        return;
    };

    if let Some(inp_idx) = st.editing_input.take() {
        let form_idx = {
            let tab = st.active_mut();
            if inp_idx < tab.doc.input_count {
                tab.doc.inputs[inp_idx].set_value(val);
                let line_idx = tab.doc.inputs[inp_idx].line_idx as usize;
                let fi = usize::from(tab.doc.inputs[inp_idx].form_idx);
                if line_idx < tab.doc.line_count {
                    let b = val.as_bytes();
                    let take = b.len().min(tab.doc.lines[line_idx].text.len());
                    tab.doc.lines[line_idx].text[..take].copy_from_slice(&b[..take]);
                    tab.doc.lines[line_idx].text_len = take as u8;
                }
                Some(fi)
            } else {
                None
            }
        };
        if let Some(fi) = form_idx {
            // Auto-submit single-field search forms (e.g. DuckDuckGo/Wikipedia) right after OSK confirm.
            let editable_cnt = st.active().doc.inputs[..st.active().doc.input_count]
                .iter()
                .filter(|i| usize::from(i.form_idx) == fi && i.is_editable_text())
                .count();
            if editable_cnt <= 1 && !val.trim().is_empty() {
                st.submit_form(fi, max_cols);
            }
        }
        return;
    }

    st.queue_navigate(val, true, max_cols);
}
