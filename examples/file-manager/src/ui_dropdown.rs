//! Modal renderer for the interactive Language & PS2 Video Resolution dropdown selector.

use ps2::prelude::*;

use crate::browser::BrowserApp;
use crate::dropdown::{DropdownKind, BUILTIN_LANGS};
use crate::i18n::UiLang;
use crate::settings::FM_RESOLUTIONS;
use crate::ui_theme::{BG_ROW_ALT, BG_ROW_SEL, BORDER_ACCENT, MODAL_BG};

struct DropdownStrings {
    title: &'static str,
    active_tag: &'static str,
    saved_tag: &'static str,
    hint_top: &'static str,
    hint_bottom: &'static str,
}

fn strings_for(lang: UiLang, kind: DropdownKind) -> DropdownStrings {
    match (lang, kind) {
        (UiLang::En, DropdownKind::Language) => DropdownStrings {
            title: "SELECT UI LANGUAGE",
            active_tag: "ACTIVE",
            saved_tag: "SAVED",
            hint_top: "[Up/Down] Select      [X] Apply Preview",
            hint_bottom: "[Start] Save INI      [O] Cancel / Revert",
        },
        (UiLang::En, DropdownKind::Resolution) => DropdownStrings {
            title: "SELECT PS2 VIDEO RESOLUTION",
            active_tag: "ACTIVE",
            saved_tag: "SAVED",
            hint_top: "[Up/Down] Select      [X] Test Resolution",
            hint_bottom: "[Start] Save INI      [O] Cancel / Revert",
        },
        (UiLang::Es, DropdownKind::Language) => DropdownStrings {
            title: "SELECCIONAR IDIOMA",
            active_tag: "ACTIVO",
            saved_tag: "GUARD.",
            hint_top: "[Arr/Abj] Elegir      [X] Probar",
            hint_bottom: "[Start] Guardar INI   [O] Cancelar / Volver",
        },
        (UiLang::Es, DropdownKind::Resolution) => DropdownStrings {
            title: "SELECCIONAR RESOLUCION PS2",
            active_tag: "ACTIVO",
            saved_tag: "GUARD.",
            hint_top: "[Arr/Abj] Elegir      [X] Probar",
            hint_bottom: "[Start] Guardar INI   [O] Cancelar / Volver",
        },
        (_, DropdownKind::Language) => DropdownStrings {
            title: "SELECIONAR IDIOMA",
            active_tag: "ATIVO",
            saved_tag: "SALVO",
            hint_top: "[Cima/Baixo] Escolher  [X] Aplicar",
            hint_bottom: "[Start] Salvar INI     [O] Cancelar/Reverter",
        },
        (_, DropdownKind::Resolution) => DropdownStrings {
            title: "SELECIONAR RESOLUCAO PS2",
            active_tag: "ATIVO",
            saved_tag: "SALVO",
            hint_top: "[Cima/Baixo] Escolher  [X] Testar",
            hint_bottom: "[Start] Salvar INI     [O] Cancelar/Reverter",
        },
    }
}

pub fn render_dropdown(app: &BrowserApp, w: f32, h: f32) {
    let dd = &app.dropdown;
    let count = dd.item_count(app.i18n.has_custom);
    let accent = match dd.kind {
        DropdownKind::Language => CYAN,
        DropdownKind::Resolution => GREEN,
    };
    let s = strings_for(app.i18n.active, dd.kind);

    let row_h = 22.0;
    let mw = (w - 32.0).min(404.0);
    let mh = 42.0 + (count as f32) * row_h + 44.0;
    let mx = ((w - mw) * 0.5).max(8.0);
    let my = ((h - mh) * 0.5).max(8.0);

    draw_panel(mx, my, mw, mh, MODAL_BG, accent);
    text_shadow!(mx + 16.0, my + 12.0, accent, "{}", s.title);
    text_right!(mx + mw - 16.0, my + 12.0, GRAY, "{}/{}", dd.cursor + 1, count);
    draw_rect(mx + 12.0, my + 30.0, mw - 24.0, 1.0, BORDER_ACCENT);

    let list_y = my + 38.0;
    for i in 0..count {
        let ry = list_y + (i as f32) * row_h;
        let is_cursor = i == dd.cursor;
        let is_applied = i == dd.applied_idx;
        let is_saved = i == dd.saved_idx;

        if is_cursor {
            draw_rect(mx + 12.0, ry, mw - 24.0, row_h - 2.0, BG_ROW_SEL);
            draw_rect(mx + 12.0, ry, 3.0, row_h - 2.0, YELLOW);
        } else if (i & 1) == 1 {
            draw_rect(mx + 12.0, ry, mw - 24.0, row_h - 2.0, BG_ROW_ALT);
        }

        let bullet = if is_applied { "[*]" } else { "[ ]" };
        text!(
            mx + 22.0,
            ry + 5.0,
            if is_applied { accent } else { GRAY },
            "{}",
            bullet
        );

        let label = match dd.kind {
            DropdownKind::Language => BUILTIN_LANGS
                .get(i)
                .map(|&(_, lbl)| lbl)
                .unwrap_or("EXT   - Externo (LANG.INI)"),
            DropdownKind::Resolution => FM_RESOLUTIONS
                .get(i)
                .map(|r| r.label)
                .unwrap_or(""),
        };
        text!(
            mx + 50.0,
            ry + 5.0,
            if is_cursor { WHITE } else { rgb(215, 224, 240) },
            "{}",
            label
        );

        if is_applied {
            text_right!(mx + mw - 20.0, ry + 5.0, accent, "{}", s.active_tag);
        } else if is_saved {
            text_right!(mx + mw - 20.0, ry + 5.0, GRAY, "{}", s.saved_tag);
        }
    }

    let foot_y = my + mh - 36.0;
    draw_rect(mx + 12.0, foot_y - 6.0, mw - 24.0, 1.0, BORDER_ACCENT);
    text!(mx + 16.0, foot_y, YELLOW, "{}", s.hint_top);
    text!(mx + 16.0, foot_y + 16.0, CYAN, "{}", s.hint_bottom);
}
