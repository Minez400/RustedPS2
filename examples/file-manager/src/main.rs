#![no_std]
#![no_main]

mod browser;
mod browser_actions;
mod clipboard;
mod dropdown;
mod encoding;
mod i18n;
mod osk;
mod paged_viewer;
mod pane_state;
mod settings;
mod text_editor;
mod text_kbd;
mod transfer;
mod ui_dropdown;
mod ui_editor;
mod ui_modals;
mod ui_panes;
mod ui_preview;
mod ui_theme;
mod vfs_helpers;
mod vfs_ops;
mod vfs_rw;

use ps2::prelude::*;
use ps2::screen::Screen;

use browser::{BrowserApp, LayoutMode, ACTION_ITEMS};
use osk::OskOutcome;
use paged_viewer::PreviewOutcome;
use text_editor::EditorOutcome;
use ui_theme::BG_CLEAR;
use vfs_ops::DEVICES;

static APP: StaticSlot<BrowserApp> = StaticSlot::new(BrowserApp::new());

struct RepeatNav {
    hold_up: f32,
    hold_down: f32,
}

impl RepeatNav {
    const fn new() -> Self {
        Self {
            hold_up: 0.0,
            hold_down: 0.0,
        }
    }

    fn poll_delta(&mut self, p0: ps2::api::PadHandle, dt: f32) -> isize {
        let ay = p0.left_stick_deadzone(0.45)[1];
        let up = p0.down(Btn::Up) || ay < -0.5;
        let down = p0.down(Btn::Down) || ay > 0.5;

        let mut step = 0isize;
        if p0.just_pressed(Btn::Up) {
            step -= 1;
            self.hold_up = 0.26;
        } else if up {
            self.hold_up -= dt;
            if self.hold_up <= 0.0 {
                step -= 1;
                self.hold_up = 0.065;
            }
        } else {
            self.hold_up = 0.0;
        }

        if p0.just_pressed(Btn::Down) {
            step += 1;
            self.hold_down = 0.26;
        } else if down {
            self.hold_down -= dt;
            if self.hold_down <= 0.0 {
                step += 1;
                self.hold_down = 0.065;
            }
        } else {
            self.hold_down = 0.0;
        }
        step
    }
}

#[ps2::main]
fn main() {
    Screen::set_dither(false);
    Screen::clear(BG_CLEAR);

    let app = APP.take().expect("file manager state initialized once");
    app.init_mounts();

    let mut nav = RepeatNav::new();

    while next_frame() {
        let p0 = pad(0);
        let dt = dt();

        if app.job.active {
            if p0.just_pressed(Btn::Circle) {
                app.job.cancel();
                app.set_status("Transferencia cancelada.");
                app.refresh_pane(0);
                app.refresh_pane(1);
            } else {
                app.tick_transfer();
            }
            render_all(app);
            continue;
        }

        if app.editor.active {
            if let EditorOutcome::Closed { saved } = app.editor.handle_input(p0, dt) {
                if saved {
                    app.probe_mc_summaries();
                    app.refresh_pane(0);
                    app.refresh_pane(1);
                    app.set_status("Arquivo salvo pelo editor.");
                }
            }
            render_all(app);
            continue;
        }

        if app.osk.active {
            if let OskOutcome::Confirmed(purpose) = app.osk.handle_input(p0) {
                app.confirm_osk(purpose);
            }
            render_all(app);
            continue;
        }

        if app.dropdown.active {
            app.handle_dropdown_input(p0);
            render_all(app);
            continue;
        }

        if app.menu.active {
            let n = ACTION_ITEMS.len();
            if p0.just_pressed(Btn::Up) {
                app.menu.cursor = (app.menu.cursor + n - 1) % n;
            } else if p0.just_pressed(Btn::Down) {
                app.menu.cursor = (app.menu.cursor + 1) % n;
            } else if p0.just_pressed(Btn::Circle) || p0.just_pressed(Btn::Triangle) {
                app.menu.active = false;
            } else if p0.just_pressed(Btn::Cross) {
                let op = ACTION_ITEMS[app.menu.cursor].0;
                app.execute_action(op);
            }
            render_all(app);
            continue;
        }

        if app.preview.active {
            if let PreviewOutcome::SwitchToEditor = app.preview.handle_input(p0, dt) {
                app.open_editor_from_preview();
            }
            render_all(app);
            continue;
        }

        if app.confirm_delete {
            if p0.just_pressed(Btn::Cross) {
                app.start_delete();
            } else if p0.just_pressed(Btn::Circle) {
                app.confirm_delete = false;
                app.set_status("Exclusao cancelada.");
            }
            render_all(app);
            continue;
        }

        if let Some(slot) = app.confirm_format_mc {
            if p0.just_pressed(Btn::Cross) {
                app.confirm_mc_format(slot);
            } else if p0.just_pressed(Btn::Circle) {
                app.confirm_format_mc = None;
                app.set_status("Formatacao cancelada.");
            }
            render_all(app);
            continue;
        }

        if app.confirm_format_hdd {
            if p0.just_pressed(Btn::Cross) {
                app.confirm_hdd_format();
            } else if p0.just_pressed(Btn::Circle) {
                app.confirm_format_hdd = false;
                app.set_status("Formatacao do HD cancelada.");
            }
            render_all(app);
            continue;
        }

        if app.hw_info {
            if p0.just_pressed(Btn::Circle) || p0.just_pressed(Btn::Cross) || p0.just_pressed(Btn::Triangle) {
                app.hw_info = false;
            }
            render_all(app);
            continue;
        }

        let vis_rows = ui_panes::pane_visible_rows(screen_size().1 as f32);
        let step = nav.poll_delta(p0, dt);
        if step != 0 {
            let pane = app.pane_mut();
            if pane.count > 0 {
                if step < 0 {
                    pane.selected = pane.selected.saturating_sub((-step) as usize);
                } else {
                    pane.selected = (pane.selected + step as usize).min(pane.count - 1);
                }
                pane.ensure_scroll(vis_rows);
            }
        }

        if p0.just_pressed(Btn::L1) {
            let next = (app.pane().device_idx + DEVICES.len() - 1) % DEVICES.len();
            app.switch_device(next);
        } else if p0.just_pressed(Btn::R1) {
            let next = (app.pane().device_idx + 1) % DEVICES.len();
            app.switch_device(next);
        } else if p0.just_pressed(Btn::Select) {
            app.layout = app.layout.toggle();
        } else if p0.just_pressed(Btn::Left) {
            if matches!(app.layout, LayoutMode::DualPane) {
                app.active_pane = 0;
            } else {
                app.go_up();
            }
        } else if p0.just_pressed(Btn::Right) {
            if matches!(app.layout, LayoutMode::DualPane) {
                app.active_pane = 1;
            } else if !app.pane().at_device_root && !app.pane().in_misc {
                let pane = app.pane_mut();
                pane.sort = pane.sort.next();
                let count = pane.count;
                let sort = pane.sort;
                vfs_ops::sort_entries(&mut pane.entries, count, sort);
            }
        } else if p0.just_pressed(Btn::Cross) {
            app.enter_selected();
        } else if p0.just_pressed(Btn::Circle) {
            app.go_up();
        } else if p0.just_pressed(Btn::Square) {
            app.pane_mut().toggle_current_mark();
            app.pane_mut().ensure_scroll(vis_rows);
        } else if p0.just_pressed(Btn::Triangle) {
            app.menu.cursor = 0;
            app.menu.active = true;
        } else if p0.just_pressed(Btn::L2) {
            app.copy_to_clipboard(false);
        } else if p0.just_pressed(Btn::R2) {
            app.copy_to_clipboard(true);
        } else if p0.just_pressed(Btn::Start) {
            app.start_paste();
        }

        render_all(app);
    }
}

fn render_all(app: &mut BrowserApp) {
    let (sw, sh) = screen_size();
    let w = sw as f32;
    let h = sh as f32;
    ui_panes::render_workspace(app, w, h);
    ui_modals::render_modals(app, w, h);
}
