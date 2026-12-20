//! PS3 pointer cursor, floating URL tooltip, slide-out side menu, bookmarks drawer, and smart OSK.

use ps2::draw::{BlendMode, Draw};
use ps2::prelude::*;

use crate::browser::{BrowserState, OSK_COLS, OSK_KEYS, OSK_KEYS_SHIFT, OSK_ROWS};
use crate::pages::{BOOKMARKS, OSK_SHORTCUTS, SPEED_DIAL};
use crate::ui::{clip_prefix_utf8, clip_suffix_utf8, draw_pill};
use crate::ui_layout::{HitTarget, CHROME_H, FOOTER_H};

pub const MENU_ITEMS: [&str; 10] = [
    "Digitar URL / Pesquisar",
    "Nova Aba (+)",
    "Fechar Aba Atual",
    "Favoritos (*)",
    "Alternar Tema Claro/Escuro",
    "Alternar Modo Leitura",
    "Alternar Imagens ON/OFF",
    "Recarregar Pagina",
    "Reconectar Rede (DHCP)",
    "Guia de Rede PCSX2 (DEV9)",
];

/// Draws the classic PS3-style crisp white pointer arrow with dark outline (glows cyan on hover).
pub fn draw_ps3_cursor(x: f32, y: f32, interactive: bool) {
    if interactive {
        Draw::circle(x, y, 7.5, rgba(48, 176, 255, 0x3A), true);
        Draw::circle(x, y, 7.5, rgb(64, 212, 255), false);
    }
    // Outer dark border triangle
    let border = rgb(10, 14, 24);
    Draw::triangle(
        [x - 1.0, y - 1.5],
        [x - 1.0, y + 17.5],
        [x + 13.5, y + 11.5],
        [border, border, border],
        BlendMode::Opaque,
    );
    // Inner crisp arrow body
    let fill = if interactive { rgb(172, 236, 255) } else { WHITE };
    let tip = if interactive { rgb(56, 188, 255) } else { rgb(228, 236, 248) };
    Draw::triangle(
        [x, y],
        [x, y + 15.0],
        [x + 11.5, y + 10.5],
        [tip, fill, fill],
        BlendMode::Opaque,
    );
    // Small pointer tail
    Draw::line(x + 4.0, y + 12.0, x + 8.0, y + 18.0, border);
    Draw::line(x + 5.0, y + 12.0, x + 9.0, y + 18.0, fill);
}

/// Floating bottom-left URL preview pill (identical to Chrome / PS3 browser hover preview).
pub fn draw_hover_url_tooltip(st: &BrowserState, hover: HitTarget, h: f32) {
    let preview: Option<&str> = match hover {
        HitTarget::SpeedDialTile(i) => SPEED_DIAL.get(i).map(|t| t.url),
        HitTarget::SpeedDialNetGuide => Some("about:network"),
        HitTarget::SpeedDialHelp => Some("about:help"),
        HitTarget::DocLink(idx) => {
            let tab = st.active();
            if idx < tab.doc.link_count {
                Some(tab.doc.links[idx].href_str())
            } else {
                None
            }
        }
        HitTarget::NetBadge => Some("Clique para reconectar rede / guia DEV9"),
        HitTarget::UrlBar | HitTarget::SpeedDialSearch => Some("Clique para digitar URL ou buscar"),
        HitTarget::FormInput(_) => Some("Clique [X] para editar campo de formulario"),
        HitTarget::FormSubmit(_) => Some("Clique [X] para enviar formulario"),
        _ => None,
    };

    if let Some(url) = preview {
        let shown = clip_prefix_utf8(url, 62);
        let tw = ((shown.len() as f32) * 6.0 + 18.0).clamp(110.0, 400.0);
        let ty = h - FOOTER_H - 22.0;
        Draw::rect(8.0, ty, tw, 18.0, rgba(16, 24, 38, 0x74));
        Draw::rect_outline(8.0, ty, tw, 18.0, 1.0, rgb(64, 152, 236));
        text!(16.0, ty + 5.0, rgb(210, 234, 255), "{}", shown);
    }
}

/// Classic PS3 right-edge slide-out browser sidebar triggered by `[Triangle]` or clicking `MENU`.
pub fn draw_side_menu(st: &BrowserState, w: f32, h: f32) {
    Draw::rect(0.0, CHROME_H, w, h - CHROME_H - FOOTER_H, rgba(6, 10, 18, 0x44));
    let mw = 238.0;
    let mx = w - mw;
    let my = CHROME_H;
    let mh = h - CHROME_H - FOOTER_H;
    Draw::rect_gradient(mx, my, mw, mh, rgb(22, 32, 52), rgb(14, 20, 34));
    Draw::rect(mx, my, 2.0, mh, rgb(64, 176, 255));

    text_shadow!(mx + 16.0, my + 14.0, CYAN, "MENU DO NAVEGADOR");
    Draw::rect(mx + 12.0, my + 30.0, mw - 24.0, 1.0, rgb(54, 80, 122));

    for (i, &label) in MENU_ITEMS.iter().enumerate() {
        let ry = my + 36.0 + (i as f32) * 26.0;
        let sel = i == st.menu_cursor;
        if sel {
            draw_pill(mx + 10.0, ry, mw - 20.0, 22.0, rgb(36, 98, 186));
        }
        text!(
            mx + 20.0,
            ry + 7.0,
            if sel { WHITE } else { rgb(206, 220, 240) },
            "{}",
            label
        );
    }

    let reader_s = if st.reader_mode { "ON" } else { "OFF" };
    let img_s = if st.load_images { "ON" } else { "OFF" };
    let prx_s = if st.proxy_url_len > 0 { "ON" } else { "OFF" };
    text!(
        mx + 14.0,
        my + mh - 24.0,
        rgb(142, 168, 204),
        "Leit:{} Img:{} Proxy:{}",
        reader_s,
        img_s,
        prx_s
    );
}

pub fn draw_bookmarks_modal(st: &BrowserState, w: f32, h: f32) {
    Draw::rect(0.0, CHROME_H, w, h - CHROME_H - FOOTER_H, rgba(6, 10, 18, 0x52));
    let mw = 440.0;
    let mh = 56.0 + (BOOKMARKS.len() as f32) * 26.0 + 24.0;
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    draw_panel(mx, my, mw, mh, rgba(16, 24, 42, 0x7A), rgb(64, 178, 255));
    text_shadow!(mx + 18.0, my + 12.0, CYAN, "FAVORITOS RAPIDOS");
    Draw::rect(mx + 14.0, my + 29.0, mw - 28.0, 1.0, rgb(56, 86, 134));

    for (i, &(name, url)) in BOOKMARKS.iter().enumerate() {
        let ry = my + 38.0 + (i as f32) * 26.0;
        let sel = i == st.bookmark_cursor;
        if sel {
            draw_pill(mx + 12.0, ry, mw - 24.0, 22.0, rgb(34, 96, 184));
        }
        text!(
            mx + 22.0,
            ry + 7.0,
            if sel { YELLOW } else { WHITE },
            "{}",
            clip_prefix_utf8(name, 36)
        );
        text_right!(
            mx + mw - 20.0,
            ry + 7.0,
            if sel { rgb(210, 236, 255) } else { rgb(132, 152, 184) },
            "{}",
            clip_prefix_utf8(url, 26)
        );
    }
}

pub fn draw_url_osk_modal(st: &BrowserState, w: f32, h: f32) {
    Draw::rect(0.0, CHROME_H, w, h - CHROME_H - FOOTER_H, rgba(6, 10, 18, 0x56));
    let mw = 486.0;
    let mh = 262.0;
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    draw_panel(mx, my, mw, mh, rgba(16, 24, 42, 0x7A), rgb(64, 178, 255));
    let osk_title = if st.editing_input.is_some() {
        "PREENCHER CAMPO DE FORMULARIO"
    } else {
        "ENDERECO URL OU PESQUISA WEB"
    };
    text_shadow!(mx + 16.0, my + 12.0, CYAN, "{}", osk_title);
    text_right!(
        mx + mw - 16.0,
        my + 12.0,
        if st.osk_shift { YELLOW } else { rgb(146, 174, 210) },
        "[L1/R1] SHIFT: {}",
        if st.osk_shift { "ON" } else { "OFF" }
    );

    // Bright input field
    draw_pill(mx + 14.0, my + 30.0, mw - 28.0, 26.0, WHITE);
    let shown = clip_suffix_utf8(st.osk_str(), 68);
    text!(mx + 24.0, my + 39.0, rgb(18, 26, 40), "{}_", shown);

    // Quick-insert chips row (http://, .com, .org, .net, frogfind, LIMPAR)
    let chip_y = my + 64.0;
    let chip_w = 73.0;
    for (i, &(label, _)) in OSK_SHORTCUTS.iter().enumerate() {
        let cx = mx + 16.0 + (i as f32) * (chip_w + 4.0);
        let sel = st.osk_shortcut_idx == Some(i);
        draw_pill(
            cx,
            chip_y,
            chip_w,
            20.0,
            if sel { rgb(42, 126, 236) } else { rgb(28, 42, 68) },
        );
        text_center!(
            cx + chip_w * 0.5,
            chip_y + 6.0,
            1.0,
            if sel { YELLOW } else { rgb(186, 218, 255) },
            "{}",
            label
        );
    }

    // QWERTY grid
    let sx = mx + 18.0;
    let sy = my + 94.0;
    for r in 0..OSK_ROWS {
        for c in 0..OSK_COLS {
            let kx = sx + (c as f32) * 37.5;
            let ky = sy + (r as f32) * 30.0;
            let sel = st.osk_shortcut_idx.is_none() && r == st.osk_row && c == st.osk_col;
            draw_panel(
                kx,
                ky,
                34.0,
                25.0,
                if sel { rgb(42, 118, 224) } else { rgb(24, 34, 54) },
                if sel { YELLOW } else { rgb(56, 78, 114) },
            );
            let keys = if st.osk_shift { &OSK_KEYS_SHIFT } else { &OSK_KEYS };
            let k = keys[r][c];
            match k {
                b'\x08' => text!(kx + 5.0, ky + 8.0, ORANGE, "DEL"),
                b'\x0D' => text!(kx + 9.0, ky + 8.0, GREEN, "IR"),
                b'\x1B' => text!(kx + 5.0, ky + 8.0, RED, "ESC"),
                b' ' => text!(kx + 5.0, ky + 8.0, CYAN, "SPC"),
                _ => {
                    let s = [k];
                    text!(
                        kx + 13.0,
                        ky + 8.0,
                        WHITE,
                        "{}",
                        core::str::from_utf8(&s).unwrap_or("?")
                    );
                }
            }
        }
    }
    text!(
        mx + 16.0,
        my + mh - 20.0,
        rgb(166, 198, 236),
        "Dica: digite um dominio (info.cern.ch) ou palavras para buscar no FrogFind!"
    );
}
