#![no_std]
#![no_main]

mod browser;
mod browser_errors;
mod browser_load;
mod config;
mod images;
mod images_render;
mod input_ext;
mod input_nav;
mod pages;
mod tab;
mod ui;
mod ui_doc;
mod ui_layout;
mod ui_overlays;
mod video_audio;
mod video_demux;
mod video_hud;
mod video_stream;
mod video_url;

use ps2::prelude::*;
use ps2::screen::Screen;

use browser::{BrowserState, OverlayMode};
use config::BrowserConfig;
use input_ext::UsbInputBridge;
use input_nav::{
    apply_scroll_accum, confirm_osk, dispatch_click, handle_bookmarks_input, handle_doc_dpad,
    handle_menu_input, handle_osk_input, handle_speed_dial_dpad, handle_video_input,
};
use ui_layout::{hit_test, visible_doc_rows, HitTarget, CHROME_H, FOOTER_H};

/// Anti-aliased 13px lowercase + PT-BR font (SIL OFL CascadiaCode, 11 KB, 1 GS VRAM page).
static BROWSER_FONT_BYTES: &[u8] = include_bytes!("../assets/browser_ui.ps2font");

static BROWSER: StaticSlot<BrowserState> = StaticSlot::new(BrowserState::new());

#[ps2::main(resolution = "640x448", depth = 32)]
fn main() {
    Screen::set_dither(false);
    Screen::clear(rgb(14, 19, 30));

    let st = BROWSER.take().expect("browser state initialized once");
    st.doc_font =
        try_load_font_pinned("browser_ui", BROWSER_FONT_BYTES).unwrap_or(FontHandle::DEFAULT);
    let cfg = BrowserConfig::load_from_disk();
    st.apply_config(&cfg);
    let mut usb = UsbInputBridge::new();
    usb.init();

    let (init_w, _) = screen_size();
    let char_w = measure_text(st.doc_font, 1.0, "M").0.max(6.0);
    let init_cols = (((init_w as f32) - 48.0) / char_w) as usize;
    st.navigate_immediate(cfg.homepage_str(), true, init_cols);
    // Start embedded native pure-Rust DEV9/SMAP + EE TCP/IP + DHCP without blocking boot.
    st.start_network_background();

    let mut scroll_accum = 0.0f32;

    while next_frame() {
        let p = pad(0);
        let delta = dt().min(0.05);
        let (sw, sh) = screen_size();
        let w = sw as f32;
        let h = sh as f32;
        let max_cols = ((w - 48.0) / char_w) as usize;
        let vis = visible_doc_rows(h);

        st.poll_network_background();
        let usb_ev = usb.poll(st, w, h);

        // Full-screen Cinema Video Player loop when streaming R2VS YouTube video + SPU2 audio.
        if st.video.active {
            if !handle_video_input(st, p, usb_ev, max_cols) {
                st.video.pump(delta);
                st.video.render(w, h);
            }
            continue;
        }

        // If a navigation was queued on the previous frame, animate for 1 frame then fetch.
        if st.is_loading() {
            st.loading_anim = st.loading_anim.wrapping_add(1);
            if st.loading_anim >= 2 {
                st.pump_pending_navigation(max_cols);
            }
            let hover = hit_test(st, w, h, st.cursor_x, st.cursor_y);
            ui::render_browser(st, hover, w, h);
            continue;
        }

        match st.overlay {
            OverlayMode::Menu => {
                if usb_ev.cancel_overlay {
                    st.overlay = OverlayMode::None;
                } else {
                    handle_menu_input(st, p, max_cols);
                }
                ui::render_browser(st, HitTarget::None, w, h);
                continue;
            }
            OverlayMode::Bookmarks => {
                if usb_ev.cancel_overlay {
                    st.overlay = OverlayMode::None;
                } else {
                    handle_bookmarks_input(st, p, max_cols);
                }
                ui::render_browser(st, HitTarget::None, w, h);
                continue;
            }
            OverlayMode::Osk => {
                if usb_ev.confirm_osk {
                    confirm_osk(st, max_cols);
                } else if usb_ev.cancel_overlay {
                    st.editing_input = None;
                    st.overlay = OverlayMode::None;
                } else {
                    handle_osk_input(st, p, max_cols);
                }
                ui::render_browser(st, HitTarget::None, w, h);
                continue;
            }
            OverlayMode::None => {}
        }

        // 1. PS3 Analog Pointer Cursor (Left Stick with quadratic precision curve)
        let ls = p.left_stick_deadzone(0.16);
        if ls[0] != 0.0 || ls[1] != 0.0 {
            let speed = 340.0;
            let vx = ls[0] * (0.35 + 0.65 * abs_f32(ls[0])) * speed * delta;
            let vy = ls[1] * (0.35 + 0.65 * abs_f32(ls[1])) * speed * delta;
            st.cursor_x = (st.cursor_x + vx).clamp(2.0, w - 4.0);
            st.cursor_y = (st.cursor_y + vy).clamp(2.0, h - 4.0);

            if !st.active().is_home_speed_dial() {
                if st.cursor_y >= h - FOOTER_H - 12.0 && vy > 0.0 {
                    scroll_accum += 8.5 * delta;
                } else if st.cursor_y <= CHROME_H + 14.0 && vy < 0.0 {
                    scroll_accum -= 8.5 * delta;
                }
            }
        }

        // 2. Smooth Vertical Scroll (Right Stick + USB Mouse Wheel)
        let rs = p.right_stick_deadzone(0.18);
        if rs[1] != 0.0 && !st.active().is_home_speed_dial() {
            scroll_accum += rs[1] * 22.0 * delta;
        }
        if usb_ev.wheel_scroll != 0 && !st.active().is_home_speed_dial() {
            scroll_accum -= f32::from(usb_ev.wheel_scroll) * 3.0;
        }
        apply_scroll_accum(st, &mut scroll_accum, vis);

        // 3. Effortless D-Pad Navigation
        if st.active().is_home_speed_dial() {
            handle_speed_dial_dpad(st, p, w);
        } else {
            handle_doc_dpad(st, p, w, vis);
        }

        // 4. Compute pointer hover target & keep focused link synced on hover
        let hover = hit_test(st, w, h, st.cursor_x, st.cursor_y);
        if let HitTarget::DocLink(lk) = hover {
            st.active_mut().selected_link = lk;
        } else if let HitTarget::SpeedDialTile(tile) = hover {
            st.speed_dial_cursor = tile;
        }

        // 5. DualShock 2 + USB Mouse/Keyboard Actions
        if p.just_pressed(Btn::Cross) || usb_ev.left_click {
            dispatch_click(st, hover, max_cols);
        } else if p.just_pressed(Btn::Circle) || p.just_pressed(Btn::L1) || usb_ev.right_click {
            st.go_back(max_cols);
        } else if p.just_pressed(Btn::R1) {
            st.go_forward(max_cols);
        } else if p.just_pressed(Btn::L2) && st.tab_count > 1 {
            let next = (st.active_tab + st.tab_count - 1) % st.tab_count;
            st.switch_tab(next);
        } else if p.just_pressed(Btn::R2) && st.tab_count > 1 {
            let next = (st.active_tab + 1) % st.tab_count;
            st.switch_tab(next);
        } else if p.just_pressed(Btn::Triangle) {
            st.menu_cursor = 0;
            st.overlay = OverlayMode::Menu;
        } else if p.just_pressed(Btn::Start) || usb_ev.open_url {
            st.open_url_osk();
        } else if p.just_pressed(Btn::Select) {
            st.overlay = OverlayMode::Bookmarks;
        } else if p.just_pressed(Btn::R3) || usb_ev.toggle_reader {
            st.reader_mode = !st.reader_mode;
            st.save_current_config();
            if !st.active().is_home_speed_dial() {
                st.reload_current(max_cols);
            }
        } else if usb_ev.reload && !st.active().is_home_speed_dial() {
            st.reload_current(max_cols);
        }

        st.pump_next_image();
        ui::render_browser(st, hover, w, h);
    }
}

#[inline]
fn abs_f32(v: f32) -> f32 {
    if v < 0.0 { -v } else { v }
}
