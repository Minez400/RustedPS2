//! PS3 / Console-style browser chrome, tabs, Speed Dial start page, and Light/Dark web renderer.

use ps2::draw::Draw;
use ps2::prelude::*;
use ps2::system::System;

use crate::browser::{BrowserState, NetState, OverlayMode, MAX_TABS};
use crate::pages::SPEED_DIAL;
use crate::ui_doc;
use crate::ui_layout::{
    btn_back_rect, btn_bookmarks_rect, btn_forward_rect, btn_home_rect, btn_menu_rect,
    btn_reload_rect, btn_theme_rect, close_tab_rect, net_badge_rect, new_tab_rect,
    speed_dial_help_rect, speed_dial_net_guide_rect, speed_dial_search_rect, speed_dial_tile_rect,
    tab_rect, url_bar_rect, viewport_rect, HitTarget, CHROME_H, FOOTER_H, TAB_BAR_H, TOOLBAR_H,
    TOOLBAR_Y,
};
use crate::ui_overlays;

pub fn clip_prefix_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

pub fn clip_suffix_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut start = s.len() - max_bytes;
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    &s[start..]
}

pub fn draw_pill(x: f32, y: f32, w: f32, h: f32, color: Rgba32) {
    let r = (h * 0.5).min(w * 0.5);
    let cy = y + h * 0.5;
    Draw::circle(x + r, cy, r, color, true);
    Draw::circle(x + w - r, cy, r, color, true);
    if w > r * 2.0 {
        Draw::rect(x + r, y, w - r * 2.0, h, color);
    }
}

pub fn render_browser(st: &BrowserState, hover: HitTarget, w: f32, h: f32) {
    // 1. Top PS3 XMB-inspired Browser Chrome (Tabs + Address Toolbar + Loading bar)
    draw_tab_strip(st, hover, w);
    draw_toolbar(st, hover, w);

    // 2. Web Viewport (Speed Dial or HTML Document)
    let vp = viewport_rect(w, h);
    if st.active().is_home_speed_dial() {
        draw_speed_dial(st, hover, vp.x, vp.y, vp.w, vp.h);
    } else {
        ui_doc::draw_web_document(st, hover, vp.x, vp.y, vp.w, vp.h);
    }

    // 3. Bottom Browser Status & Quick-Hint Bar
    draw_footer(st, hover, w, h);

    // 4. Floating Overlays (PS3 Side Menu / Bookmarks / OSK) + Pointer Cursor on top
    match st.overlay {
        OverlayMode::Menu => ui_overlays::draw_side_menu(st, w, h),
        OverlayMode::Bookmarks => ui_overlays::draw_bookmarks_modal(st, w, h),
        OverlayMode::Osk => ui_overlays::draw_url_osk_modal(st, w, h),
        OverlayMode::None => {
            ui_overlays::draw_hover_url_tooltip(st, hover, h);
            ui_overlays::draw_ps3_cursor(st.cursor_x, st.cursor_y, hover.is_interactive());
        }
    }
}

fn draw_tab_strip(st: &BrowserState, hover: HitTarget, w: f32) {
    Draw::rect_gradient(0.0, 0.0, w, TAB_BAR_H, rgb(14, 19, 30), rgb(20, 27, 42));

    for i in 0..st.tab_count {
        let tr = tab_rect(i);
        let is_active = i == st.active_tab;
        let is_hov = hover == HitTarget::Tab(i) || hover == HitTarget::CloseTab(i);
        let bg = if is_active {
            rgb(34, 46, 68)
        } else if is_hov {
            rgb(26, 36, 54)
        } else {
            rgb(18, 24, 37)
        };
        Draw::rect(tr.x, tr.y, tr.w, tr.h, bg);
        if is_active {
            Draw::rect(tr.x, tr.y, tr.w, 2.0, rgb(64, 184, 255));
        } else {
            Draw::rect_outline(tr.x, tr.y, tr.w, tr.h, 1.0, rgb(34, 46, 66));
        }

        let max_ch = if st.tab_count > 1 { 12 } else { 15 };
        let lbl = clip_prefix_utf8(st.tab_at(i).tab_label(), max_ch);
        text!(
            tr.x + 7.0,
            tr.y + 7.0,
            if is_active { WHITE } else { rgb(172, 184, 204) },
            "{}",
            lbl
        );

        if st.tab_count > 1 {
            let cr = close_tab_rect(i);
            let close_hov = hover == HitTarget::CloseTab(i);
            if close_hov {
                draw_pill(cr.x, cr.y, cr.w, cr.h, rgb(196, 52, 68));
            }
            text_center!(
                cr.x + cr.w * 0.5,
                cr.y + 3.0,
                1.0,
                if close_hov { WHITE } else { rgb(156, 170, 194) },
                "x"
            );
        }
    }

    if st.tab_count < MAX_TABS {
        let nr = new_tab_rect(st.tab_count);
        let hov = hover == HitTarget::NewTab;
        draw_pill(
            nr.x,
            nr.y,
            nr.w,
            nr.h,
            if hov { rgb(46, 98, 168) } else { rgb(24, 34, 52) },
        );
        text_center!(nr.x + nr.w * 0.5, nr.y + 5.0, 1.0, if hov { WHITE } else { CYAN }, "+");
    }

    // Live Network Status Pill (clickable -> DEV9 guide / reconnect)
    let nb = net_badge_rect(w);
    let nb_hov = hover == HitTarget::NetBadge;
    let (dot_col, txt_col, bg) = match st.net_state {
        NetState::Online(_) => (rgb(46, 224, 128), rgb(196, 255, 220), rgb(18, 46, 38)),
        NetState::DhcpPending => (rgb(250, 198, 56), rgb(255, 232, 150), rgb(52, 42, 18)),
        NetState::Idle | NetState::Unavailable => {
            (rgb(240, 96, 84), rgb(255, 196, 188), rgb(54, 24, 28))
        }
    };
    draw_pill(
        nb.x,
        nb.y,
        nb.w,
        nb.h,
        if nb_hov { rgb(44, 72, 114) } else { bg },
    );
    Draw::circle(nb.x + 10.0, nb.y + nb.h * 0.5, 3.5, dot_col, true);
    match st.net_state {
        NetState::Online([a, b, c, d]) => {
            text!(nb.x + 18.0, nb.y + 5.0, txt_col, "{}.{}.{}.{}", a, b, c, d);
        }
        NetState::DhcpPending => {
            text!(nb.x + 18.0, nb.y + 5.0, txt_col, "DHCP...");
        }
        NetState::Idle | NetState::Unavailable => {
            text!(nb.x + 18.0, nb.y + 5.0, txt_col, "SEM REDE");
        }
    }

    if let Some(clk) = System::clock() {
        text_right!(w - 10.0, 8.0, rgb(188, 202, 224), "{:02}:{:02}", clk.hour, clk.minute);
    } else {
        text_right!(w - 10.0, 8.0, rgb(188, 202, 224), "{:.0}FPS", fps());
    }
}

fn draw_toolbar(st: &BrowserState, hover: HitTarget, w: f32) {
    Draw::rect_gradient(
        0.0,
        TOOLBAR_Y,
        w,
        TOOLBAR_H,
        rgb(34, 46, 68),
        rgb(22, 31, 48),
    );
    Draw::rect(0.0, CHROME_H - 2.0, w, 2.0, rgb(16, 22, 34));

    let tab = st.active();
    let can_back = tab.history_pos > 0;
    let can_fwd = tab.history_pos + 1 < tab.history_count;

    draw_nav_btn(btn_back_rect(), "<", can_back, hover == HitTarget::Back);
    draw_nav_btn(btn_forward_rect(), ">", can_fwd, hover == HitTarget::Forward);
    draw_nav_btn(btn_reload_rect(), "R", true, hover == HitTarget::Reload);
    draw_nav_btn(btn_home_rect(), "H", true, hover == HitTarget::Home);

    // Real Browser Address Bar (crisp bright pill with dark text)
    let ub = url_bar_rect(w);
    let ub_hov = hover == HitTarget::UrlBar;
    draw_pill(
        ub.x - 1.0,
        ub.y - 1.0,
        ub.w + 2.0,
        ub.h + 2.0,
        if ub_hov { rgb(72, 192, 255) } else { rgb(56, 78, 114) },
    );
    draw_pill(ub.x, ub.y, ub.w, ub.h, rgb(244, 247, 252));

    let url = tab.url_str();
    let (scheme_tag, tag_bg) = if tab.is_home_speed_dial() {
        ("HOME", rgb(28, 116, 214))
    } else if url.starts_with("about:") {
        ("INFO", rgb(68, 92, 138))
    } else if url.starts_with("file://") {
        ("PC", rgb(18, 146, 132))
    } else if url.starts_with("https://") && tab.status_code == 200 {
        ("TLS", rgb(14, 148, 86))
    } else if tab.status_code == 200 {
        ("HTTP", rgb(36, 126, 184))
    } else {
        ("OFF", rgb(206, 76, 56))
    };
    draw_pill(ub.x + 4.0, ub.y + 4.0, 34.0, 16.0, tag_bg);
    text_center!(ub.x + 21.0, ub.y + 8.0, 1.0, WHITE, "{}", scheme_tag);

    let shown = if tab.is_home_speed_dial() {
        "Digite uma URL ou pesquise na Web..."
    } else {
        let max_u = ((ub.w - 52.0) / 6.0) as usize;
        clip_prefix_utf8(url, max_u)
    };
    let text_col = if tab.is_home_speed_dial() {
        rgb(104, 118, 140)
    } else {
        rgb(20, 28, 42)
    };
    text!(ub.x + 44.0, ub.y + 8.0, text_col, "{}", shown);

    // Bookmarks, Theme Toggle, and PS3 Menu buttons
    draw_nav_btn(btn_bookmarks_rect(w), "*", true, hover == HitTarget::Bookmarks);
    let theme_lbl = if st.light_page_theme { "L" } else { "D" };
    draw_nav_btn(btn_theme_rect(w), theme_lbl, true, hover == HitTarget::ToggleTheme);

    let mr = btn_menu_rect(w);
    let m_hov = hover == HitTarget::MenuButton;
    draw_pill(
        mr.x,
        mr.y,
        mr.w,
        mr.h,
        if m_hov { rgb(46, 118, 212) } else { rgb(42, 58, 86) },
    );
    text_center!(mr.x + mr.w * 0.5, mr.y + 8.0, 1.0, WHITE, "MENU");

    // Animated cyan loading bar right below toolbar
    if st.is_loading() {
        Draw::rect(0.0, CHROME_H - 3.0, w, 3.0, rgb(18, 40, 68));
        let bar_w = w * 0.38;
        let phase = ((st.loading_anim * 14) % (w as u32 + bar_w as u32)) as f32 - bar_w;
        let sx = phase.max(0.0);
        let ex = (phase + bar_w).min(w);
        if ex > sx {
            Draw::rect(sx, CHROME_H - 3.0, ex - sx, 3.0, rgb(64, 218, 255));
        }
    }
}

fn draw_nav_btn(r: crate::ui_layout::UiRect, label: &str, enabled: bool, hovered: bool) {
    let bg = if !enabled {
        rgb(24, 32, 48)
    } else if hovered {
        rgb(48, 126, 224)
    } else {
        rgb(44, 60, 88)
    };
    let fg = if !enabled {
        rgb(92, 106, 128)
    } else if hovered {
        WHITE
    } else {
        rgb(218, 232, 250)
    };
    draw_pill(r.x, r.y, r.w, r.h, bg);
    text_center!(r.x + r.w * 0.5, r.y + 8.0, 1.0, fg, "{}", label);
}

fn draw_speed_dial(st: &BrowserState, hover: HitTarget, x: f32, y: f32, w: f32, h: f32) {
    if st.light_page_theme {
        Draw::rect_gradient(x, y, w, h, rgb(236, 241, 249), rgb(222, 230, 244));
    } else {
        Draw::rect_gradient(x, y, w, h, rgb(14, 20, 34), rgb(22, 32, 54));
    }

    let title_col = if st.light_page_theme { rgb(20, 40, 76) } else { WHITE };
    let sub_col = if st.light_page_theme { rgb(76, 94, 120) } else { rgb(156, 178, 208) };
    text_center!(w * 0.5, y + 14.0, 1.0, title_col, "RUSTEDPS2 INTERNET BROWSER");
    text_center!(
        w * 0.5,
        y + 30.0,
        1.0,
        sub_col,
        "Escolha um site abaixo ou clique na barra para pesquisar na Web"
    );

    // Centered clickable Search / URL bar
    let sr = speed_dial_search_rect(w);
    let s_hov = hover == HitTarget::SpeedDialSearch;
    draw_pill(
        sr.x - 1.5,
        sr.y - 1.5,
        sr.w + 3.0,
        sr.h + 3.0,
        if s_hov { rgb(32, 134, 240) } else { rgb(176, 192, 216) },
    );
    draw_pill(sr.x, sr.y, sr.w, sr.h, WHITE);
    draw_pill(sr.x + sr.w - 74.0, sr.y + 3.0, 70.0, 22.0, rgb(24, 114, 224));
    text_center!(sr.x + sr.w - 39.0, sr.y + 10.0, 1.0, WHITE, "BUSCAR");
    text!(
        sr.x + 14.0,
        sr.y + 10.0,
        rgb(96, 112, 134),
        "Pesquisar com FrogFind ou digitar URL..."
    );

    // 3x2 Speed Dial visual cards
    for (i, tile) in SPEED_DIAL.iter().enumerate() {
        let tr = speed_dial_tile_rect(i, w);
        let active = hover == HitTarget::SpeedDialTile(i)
            || (hover == HitTarget::None && st.speed_dial_cursor == i);
        let card_bg = if st.light_page_theme {
            if active { WHITE } else { rgb(248, 250, 254) }
        } else if active {
            rgb(30, 44, 70)
        } else {
            rgb(20, 30, 48)
        };
        let border = if active {
            rgb(36, 136, 245)
        } else if st.light_page_theme {
            rgb(198, 210, 228)
        } else {
            rgb(48, 66, 98)
        };

        // Subtle card shadow
        Draw::rect(tr.x + 2.0, tr.y + 3.0, tr.w, tr.h, rgba(10, 18, 32, 0x26));
        Draw::rect(tr.x, tr.y, tr.w, tr.h, card_bg);
        // Colored top header bar
        Draw::rect(tr.x, tr.y, tr.w, 22.0, tile.accent);
        Draw::rect_outline(tr.x, tr.y, tr.w, tr.h, if active { 2.0 } else { 1.0 }, border);

        text!(tr.x + 8.0, tr.y + 7.0, WHITE, "{}", tile.badge);
        text_right!(tr.x + tr.w - 8.0, tr.y + 7.0, rgb(232, 242, 255), "{}", tile.domain);

        let card_title = if st.light_page_theme { rgb(20, 32, 54) } else { WHITE };
        let card_sub = if st.light_page_theme { rgb(76, 92, 116) } else { rgb(168, 186, 214) };
        text!(tr.x + 10.0, tr.y + 34.0, card_title, "{}", tile.title);
        let sub_clipped = clip_prefix_utf8(tile.subtitle, ((tr.w - 20.0) / 6.0) as usize);
        text!(tr.x + 10.0, tr.y + 54.0, card_sub, "{}", sub_clipped);
    }

    // Bottom helper pills (Network Guide & Controls)
    let ng = speed_dial_net_guide_rect(w);
    let ng_hov = hover == HitTarget::SpeedDialNetGuide;
    draw_pill(
        ng.x,
        ng.y,
        ng.w,
        ng.h,
        if ng_hov { rgb(36, 124, 226) } else { rgb(36, 52, 80) },
    );
    text_center!(ng.x + ng.w * 0.5, ng.y + 9.0, 1.0, WHITE, "Guia Rede PCSX2 (DEV9)");

    let hp = speed_dial_help_rect(w);
    let hp_hov = hover == HitTarget::SpeedDialHelp;
    draw_pill(
        hp.x,
        hp.y,
        hp.w,
        hp.h,
        if hp_hov { rgb(36, 124, 226) } else { rgb(36, 52, 80) },
    );
    text_center!(hp.x + hp.w * 0.5, hp.y + 9.0, 1.0, WHITE, "Controles do Console");
}

fn draw_footer(st: &BrowserState, hover: HitTarget, w: f32, h: f32) {
    let fy = h - FOOTER_H;
    Draw::rect_gradient(0.0, fy, w, FOOTER_H, rgb(18, 25, 38), rgb(12, 17, 28));
    Draw::rect(0.0, fy, w, 1.0, rgb(46, 68, 102));

    let hint = match st.overlay {
        OverlayMode::Menu => "[Cima/Baixo] Escolher   [X] Confirmar   [O / ^] Fechar Menu",
        OverlayMode::Bookmarks => "[Cima/Baixo] Favorito   [X] Abrir   [O / Select] Fechar",
        OverlayMode::Osk => "[Setas] Tecla   [X] Digitar   [#] Apagar   [Start] Ir   [O] Cancelar",
        OverlayMode::None => {
            if hover.is_interactive() {
                "[X] Clicar  [L] Cursor  [R] Rolar  [O] Voltar  [^] Menu"
            } else {
                "[L] Cursor  [R] Rolar  [X] Abrir  [^] Menu  [Start] URL"
            }
        }
    };
    text!(12.0, fy + 8.0, rgb(238, 214, 112), "{}", hint);

    // Compact status indicator on right when idle, dynamically clipped so it never collides with hints
    if matches!(st.overlay, OverlayMode::None) {
        let hint_px = (hint.len() as f32) * 6.0;
        let avail_px = (w - 24.0) - hint_px - 16.0;
        let max_ch = (avail_px / 6.0).max(0.0) as usize;
        if max_ch >= 8 {
            let st_s = clip_prefix_utf8(st.active().status_str(), max_ch);
            text_right!(w - 12.0, fy + 8.0, rgb(144, 186, 232), "{}", st_s);
        }
    }
}
