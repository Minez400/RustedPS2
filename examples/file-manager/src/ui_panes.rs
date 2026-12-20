//! Minimalist single/dual-pane PS2 file explorer renderer and clean 2-line footer.

use ps2::fs::{HddStatus, UsbMassStatus};
use ps2::mc::McType;
use ps2::prelude::*;

use crate::browser::{BrowserApp, LayoutMode, PaneState};
use crate::i18n::TextId;
use crate::pane_state::MISC_ITEMS;
use crate::ui_theme::{
    clip_text, draw_scrollbar, format_size, tag_color, BG_PANEL, BG_PANEL_DIM, BG_ROW_ALT,
    BG_ROW_MARK, BG_ROW_SEL, BORDER_ACCENT, BORDER_DIM,
};
use crate::vfs_ops::{DeviceKind, DEVICES};

pub fn pane_visible_rows(screen_h: f32) -> usize {
    let pane_h = (screen_h - 98.0).max(200.0);
    (((pane_h - 18.0) / 23.0) as usize).max(8)
}

pub fn render_workspace(app: &BrowserApp, w: f32, h: f32) {
    draw_header(app, w);
    let pane_h = (h - 98.0).max(200.0);
    let name_chars_single = (((w - 190.0) / 6.0) as usize).clamp(32, 96);
    let name_chars_dual = (((w * 0.5 - 165.0) / 6.0) as usize).clamp(16, 48);
    match app.layout {
        LayoutMode::UleClassic => {
            draw_pane(
                app,
                &app.panes[app.active_pane],
                true,
                [14.0, 42.0, w - 28.0, pane_h],
                name_chars_single,
            );
        }
        LayoutMode::DualPane => {
            let pw = (w - 34.0) * 0.5;
            draw_pane(
                app,
                &app.panes[0],
                app.active_pane == 0,
                [14.0, 42.0, pw, pane_h],
                name_chars_dual,
            );
            draw_pane(
                app,
                &app.panes[1],
                app.active_pane == 1,
                [20.0 + pw, 42.0, pw, pane_h],
                name_chars_dual,
            );
        }
    }
    draw_footer(app, w, h);
}

fn draw_header(app: &BrowserApp, w: f32) {
    let pane = app.pane();
    let accent = if pane.at_device_root {
        CYAN
    } else if pane.in_misc {
        YELLOW
    } else {
        pane.device().accent()
    };
    draw_panel(14.0, 8.0, w - 28.0, 28.0, BG_PANEL, accent);

    if pane.at_device_root {
        text!(24.0, 17.0, CYAN, "{}", app.i18n.t(TextId::DevRootHeader));
    } else if pane.in_misc {
        text!(24.0, 17.0, YELLOW, "{}", app.i18n.t(TextId::MiscHeader));
    } else if pane.path_len == 0 {
        text!(24.0, 17.0, accent, "{}/", pane.device().prefix());
    } else {
        text!(
            24.0,
            17.0,
            WHITE,
            "{}/{}",
            pane.device().prefix(),
            clip_text(pane.rel_path(), 48)
        );
    }

    let marked = pane.marked_count();
    if marked > 0 {
        text!(w - 260.0, 17.0, GREEN, "{}* ", marked);
    }
    let vista = match app.layout {
        LayoutMode::UleClassic => "1P",
        LayoutMode::DualPane => "2P",
    };
    let (sw, sh) = ps2::screen::Screen::size();
    text_right!(
        w - 22.0,
        17.0,
        GRAY,
        "[{}] [{}] {}x{}",
        app.i18n.active.code(),
        vista,
        sw,
        sh
    );
}

fn draw_pane(
    app: &BrowserApp,
    pane: &PaneState,
    focused: bool,
    rect: [f32; 4],
    name_chars: usize,
) {
    let [x, y, w, h] = rect;
    let border = if !focused {
        BORDER_DIM
    } else if pane.at_device_root {
        BORDER_ACCENT
    } else if pane.in_misc {
        YELLOW
    } else {
        pane.device().accent()
    };
    let bg = if focused { BG_PANEL } else { BG_PANEL_DIM };
    draw_panel(x, y, w, h, bg, border);

    if pane.count == 0 {
        text!(x + 18.0, y + 20.0, GRAY, "{}", app.i18n.t(TextId::EmptyFolder));
        return;
    }

    let vis_rows = (((h - 18.0) / 23.0) as usize).max(8);
    let start_scroll = pane.scroll.min(pane.count.saturating_sub(vis_rows));
    let end = (start_scroll + vis_rows).min(pane.count);
    let mut row = 0usize;
    let mut idx = start_scroll;
    while idx < end {
        let item = &pane.entries[idx];
        let ry = y + 10.0 + (row as f32) * 23.0;
        let is_sel = focused && idx == pane.selected;

        if is_sel {
            draw_rect(x + 6.0, ry, w - 18.0, 21.0, BG_ROW_SEL);
            draw_rect(x + 6.0, ry, 3.0, 21.0, border);
        } else if item.selected {
            draw_rect(x + 6.0, ry, w - 18.0, 21.0, BG_ROW_MARK);
        } else if (row & 1) == 1 {
            draw_rect(x + 6.0, ry, w - 18.0, 21.0, BG_ROW_ALT);
        }

        if pane.at_device_root {
            draw_device_root_row(app, x, w, ry, idx, item, is_sel);
        } else if pane.in_misc {
            let tag = if item.is_parent { ".." } else { ">" };
            text!(x + 16.0, ry + 6.0, YELLOW, "{}", tag);
            let label = match MISC_ITEMS.get(idx).copied().flatten() {
                Some(id) => app.i18n.t(id),
                None => item.name_str(),
            };
            text!(
                x + 40.0,
                ry + 6.0,
                if is_sel { WHITE } else { rgb(225, 232, 245) },
                "{}",
                clip_text(label, name_chars)
            );
            if idx == 8 {
                text_right!(x + w - 20.0, ry + 6.0, CYAN, "[{}] v", app.i18n.active.code());
            } else if idx == 9 {
                text_right!(x + w - 20.0, ry + 6.0, GREEN, "{} v", resolution_name());
            }
        } else {
            draw_fs_row(x, w, ry, item, is_sel, name_chars);
        }

        row += 1;
        idx += 1;
    }

    draw_scrollbar(
        x + w - 10.0,
        y + 10.0,
        h - 20.0,
        pane.scroll,
        pane.count,
        vis_rows,
        BORDER_ACCENT,
    );
}

fn draw_device_root_row(
    app: &BrowserApp,
    x: f32,
    w: f32,
    ry: f32,
    idx: usize,
    item: &crate::vfs_ops::FileItem,
    is_sel: bool,
) {
    if idx < DEVICES.len() {
        let dev = DEVICES[idx];
        text!(
            x + 18.0,
            ry + 6.0,
            if is_sel { WHITE } else { dev.accent() },
            "{}/",
            dev.prefix()
        );
        if w > 380.0 {
            text!(x + 108.0, ry + 6.0, GRAY, "{}", dev.description());
        }
        draw_device_badge(app, dev, x + w - 110.0, ry + 6.0);
    } else {
        text!(x + 18.0, ry + 6.0, YELLOW, "{}", item.name_str());
        if w > 380.0 {
            text!(x + 108.0, ry + 6.0, GRAY, "Ferramentas / Formatar MC / Info");
        }
    }
}

fn draw_device_badge(app: &BrowserApp, dev: DeviceKind, bx: f32, by: f32) {
    match dev {
        DeviceKind::Mc0 | DeviceKind::Mc1 => {
            let slot = usize::from(matches!(dev, DeviceKind::Mc1));
            if let Some(info) = app.mc_infos[slot] {
                if info.card_type == McType::NoCard {
                    text!(bx, by, GRAY, "Vazio");
                } else if !info.formatted {
                    text!(bx, by, RED, "Nao Form.");
                } else {
                    text!(bx, by, GREEN, "{} KB", info.free_clusters);
                }
            } else {
                text!(bx, by, GRAY, "-");
            }
        }
        DeviceKind::Mass => {
            let (lbl, col) = match app.usb_status {
                UsbMassStatus::Mounted => ("USB OK", GREEN),
                UsbMassStatus::DriversMissing => ("Sem IRX", ORANGE),
                _ => ("-", GRAY),
            };
            text!(bx, by, col, "{}", lbl);
        }
        DeviceKind::Hdd0 => {
            let (lbl, col) = match app.hdd_status {
                HddStatus::Ready => ("HDD OK", GREEN),
                HddStatus::DriversMissing => ("Sem IRX", ORANGE),
                _ => ("-", GRAY),
            };
            text!(bx, by, col, "{}", lbl);
        }
        DeviceKind::Pfs0 => {
            if app.mounted_pfs_len > 0 {
                text!(bx, by, CYAN, "{}", clip_text(app.mounted_pfs_str(), 10));
            } else {
                text!(bx, by, GRAY, "-");
            }
        }
        DeviceKind::Cdrom | DeviceKind::Host => {}
    }
}

fn draw_fs_row(
    x: f32,
    w: f32,
    ry: f32,
    item: &crate::vfs_ops::FileItem,
    is_sel: bool,
    name_chars: usize,
) {
    if item.selected {
        text!(x + 14.0, ry + 6.0, GREEN, "*");
    }
    text!(x + 28.0, ry + 6.0, tag_color(item), "{}", item.kind_tag());

    let name_col = if is_sel {
        WHITE
    } else if (item.attr & 0x4000) != 0 {
        YELLOW
    } else if item.is_dir {
        CYAN
    } else {
        rgb(222, 229, 242)
    };
    text!(
        x + 64.0,
        ry + 6.0,
        name_col,
        "{}",
        clip_text(item.name_str(), name_chars)
    );

    let mut sb = [0u8; 24];
    let size_s = if item.is_parent {
        ""
    } else if (item.attr & 0x4000) != 0 {
        "<PART>"
    } else if item.is_dir {
        "<DIR>"
    } else {
        format_size(item.size, &mut sb)
    };
    if !size_s.is_empty() {
        text!(
            x + w - 76.0,
            ry + 6.0,
            if item.is_dir { CYAN } else { GRAY },
            "{}",
            size_s
        );
    }
}

fn draw_footer(app: &BrowserApp, w: f32, h: f32) {
    if app.clipboard.count > 0 {
        let kind = if app.clipboard.cut { "Mover" } else { "Copiar" };
        text!(
            16.0,
            h - 46.0,
            GREEN,
            "{}: {} item(ns) de {} -> Va ao destino e aperte [Start]",
            kind,
            app.clipboard.count,
            app.clipboard.src_dev.prefix()
        );
    } else {
        text!(16.0, h - 46.0, CYAN, "{}", app.status_str());
    }

    draw_rect(0.0, h - 24.0, w, 24.0, rgba(8, 12, 20, 0x78));
    text!(
        16.0,
        h - 17.0,
        YELLOW,
        "{}",
        clip_text(app.i18n.t(TextId::FooterBar), 98)
    );
}
