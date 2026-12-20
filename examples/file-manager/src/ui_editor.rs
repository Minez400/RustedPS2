//! Fullscreen & windowed renderer for the PS2 `#![no_std]` Text Editor (`text_editor.rs`).

use ps2::prelude::*;

use crate::browser::BrowserApp;
use crate::encoding::{decode_display_ascii, next_char_boundary};
use crate::text_editor::{TextEditorState, KBD_COLS, KBD_ROWS, KEY_DEL, KEY_ENTER};
use crate::ui_theme::{clip_text, draw_scrollbar, BG_ROW_ALT, BG_ROW_SEL, BORDER_ACCENT, BORDER_DIM, MODAL_BG};

const CHAR_ADV_X: f32 = 6.0;
const ROW_H: f32 = 17.0;

pub fn render_text_editor(app: &mut BrowserApp, w: f32, h: f32) {
    let ed = &mut app.editor;
    let (mx, my, mw, mh) = if ed.fullscreen {
        (0.0, 0.0, w, h)
    } else {
        (18.0, 16.0, w - 36.0, h - 32.0)
    };
    draw_panel(mx, my, mw, mh, MODAL_BG, if ed.dirty { YELLOW } else { CYAN });

    let (cur_line, cur_col) = ed.cursor_line_col();
    let total_lines = ed.total_lines();
    let dirty_mark = if ed.dirty { "*" } else { "" };
    let ro_mark = if ed.read_only { " [RO]" } else { "" };
    let win_mark = if ed.fullscreen { "" } else { " [JAN]" };
    text_shadow!(
        mx + 14.0,
        my + 9.0,
        if ed.dirty { YELLOW } else { CYAN },
        "EDITOR {}{}{}{}  ({}:)",
        clip_text(ed.title_str(), 22),
        dirty_mark,
        ro_mark,
        win_mark,
        ed.dev.prefix()
    );
    text!(
        mx + mw - 224.0,
        my + 9.0,
        GRAY,
        "LN {}/{}  COL {}  |  {} B",
        cur_line + 1,
        total_lines,
        cur_col + 1,
        ed.len
    );
    draw_rect(mx + 10.0, my + 26.0, mw - 20.0, 1.0, BORDER_ACCENT);

    let kbd_h = if ed.kbd_open { 136.0 } else { 0.0 };
    let footer_h = 48.0;
    let vis_rows = (((mh - 32.0 - kbd_h - footer_h) / ROW_H) as usize).max(6);
    let left_pad = if ed.line_numbers { 44.0 } else { 14.0 };
    let vis_cols = (((mw - left_pad - 20.0) / CHAR_ADV_X) as usize).clamp(40, 128);
    ed.last_vis_rows = vis_rows;
    ed.last_vis_cols = vis_cols;

    draw_editor_viewport(ed, mx, my + 32.0, mw, vis_rows, vis_cols, cur_line, cur_col);

    if ed.kbd_open {
        let kbd_y = my + mh - footer_h - kbd_h + 2.0;
        draw_embedded_keyboard(ed, mx, kbd_y, mw);
    }

    draw_rect(mx + 10.0, my + mh - 46.0, mw - 20.0, 1.0, BORDER_DIM);
    if ed.confirm_discard {
        draw_rect(mx + 12.0, my + mh - 43.0, mw - 24.0, 20.0, rgba(96, 18, 26, 0x80));
        text!(
            mx + 16.0,
            my + mh - 39.0,
            YELLOW,
            "Alteracoes nao salvas!  [X] Salvar e Sair   [#] Descartar   [O] Voltar"
        );
    } else {
        text!(
            mx + 14.0,
            my + mh - 39.0,
            if ed.dirty { YELLOW } else { CYAN },
            "{}",
            clip_text(ed.msg_str(), 96)
        );
    }

    let legend = if ed.kbd_open {
        "[X] Inserir [L2/R2] ABC/abc/!@# [#] Apagar [L1] Espaco [R1] Enter [Start] Salvar [O/^] Cursor"
    } else if ed.read_only {
        "[D-Pad] Mover Cursor   [Select] Tela Cheia/Janela   [L3] Linhas   [O] Fechar"
    } else {
        "[X] Teclado [L1] Del [R1] Enter [#] Espaco [Select] Tela Cheia [Start] Salvar [O] Sair"
    };
    text!(mx + 14.0, my + mh - 18.0, WHITE, "{}", clip_text(legend, 102));
}

#[allow(clippy::too_many_arguments)]
fn draw_editor_viewport(
    ed: &TextEditorState,
    mx: f32,
    vy: f32,
    mw: f32,
    vis_rows: usize,
    vis_cols: usize,
    cur_line: usize,
    cur_col: usize,
) {
    let text_x = mx + if ed.line_numbers { 44.0 } else { 14.0 };
    let total_lines = ed.total_lines();
    let end_line = (ed.scroll_line + vis_rows).min(total_lines);

    let mut line_idx = 0usize;
    let mut pos = 0usize;
    let bytes = &ed.buf[..ed.len];

    while line_idx < ed.scroll_line && pos < bytes.len() {
        if bytes[pos] == b'\n' {
            line_idx += 1;
        }
        pos += 1;
    }

    for slot in 0..vis_rows {
        let cur_row = ed.scroll_line + slot;
        let ry = vy + (slot as f32) * ROW_H;
        if cur_row >= end_line {
            break;
        }

        let line_start = pos;
        while pos < bytes.len() && bytes[pos] != b'\n' {
            pos += 1;
        }
        let line_slice = &bytes[line_start..pos];
        if pos < bytes.len() && bytes[pos] == b'\n' {
            pos += 1;
        }

        if cur_row == cur_line {
            draw_rect(mx + 12.0, ry - 1.0, mw - 30.0, ROW_H - 1.0, BG_ROW_ALT);
        }

        if ed.line_numbers {
            text!(
                mx + 14.0,
                ry + 3.0,
                if cur_row == cur_line { YELLOW } else { GRAY },
                "{:>3}",
                cur_row + 1
            );
        }

        if cur_row == cur_line && cur_col >= ed.scroll_col && cur_col <= ed.scroll_col + vis_cols {
            let cx = text_x + ((cur_col - ed.scroll_col) as f32) * CHAR_ADV_X;
            draw_rect(cx - 0.5, ry + 1.0, 6.0, 11.0, rgba(40, 150, 230, 0x70));
            draw_rect(cx, ry, 2.0, 13.0, YELLOW);
        }

        // Advance past `ed.scroll_col` characters (UTF-8 or Latin-1) before decoding visible
        // columns so lines longer than 256 characters never vanish or desync with cursor_col.
        let mut byte_off = 0usize;
        let mut skipped = 0usize;
        while byte_off < line_slice.len() && skipped < ed.scroll_col {
            byte_off = next_char_boundary(line_slice, byte_off);
            skipped += 1;
        }
        if byte_off < line_slice.len() {
            let mut decoded = [b' '; 128];
            let max_vis = vis_cols.min(decoded.len());
            let dec_len = decode_display_ascii(&line_slice[byte_off..], &mut decoded[..max_vis]);
            let s = core::str::from_utf8(&decoded[..dec_len]).unwrap_or("");
            text!(text_x, ry + 3.0, WHITE, "{}", s);
        }
    }

    draw_scrollbar(
        mx + mw - 12.0,
        vy,
        (vis_rows as f32) * ROW_H,
        ed.scroll_line,
        total_lines,
        vis_rows,
        CYAN,
    );
}

fn draw_embedded_keyboard(ed: &TextEditorState, mx: f32, ky0: f32, mw: f32) {
    draw_panel(mx + 12.0, ky0, mw - 24.0, 130.0, rgb(14, 20, 34), BORDER_ACCENT);
    text!(
        mx + 22.0,
        ky0 + 6.0,
        CYAN,
        "TECLADO [{}]   ([L2/R2] Troca ABC / abc / !@#)",
        ed.kbd_page.label()
    );

    let step_x = ((mw - 48.0) / (KBD_COLS as f32)).min(46.0);
    let cell_w = step_x - 4.0;
    let start_x = mx + (mw - step_x * (KBD_COLS as f32)) * 0.5;
    let start_y = ky0 + 22.0;
    for r in 0..KBD_ROWS {
        for c in 0..KBD_COLS {
            let kx = start_x + (c as f32) * step_x;
            let ky = start_y + (r as f32) * 25.5;
            let sel = r == ed.kbd_row && c == ed.kbd_col;
            let bg = if sel { BG_ROW_SEL } else { rgb(22, 30, 48) };
            let bd = if sel { YELLOW } else { BORDER_DIM };
            draw_panel(kx, ky, cell_w, 22.0, bg, bd);

            let key = ed.key_at(r, c);
            match key {
                KEY_DEL => text!(kx + 8.0, ky + 6.0, ORANGE, "DEL"),
                KEY_ENTER => text!(kx + 8.0, ky + 6.0, GREEN, "ENT"),
                b' ' => text!(kx + 8.0, ky + 6.0, GRAY, "SPC"),
                _ => {
                    let s = [key];
                    let ch = core::str::from_utf8(&s).unwrap_or("?");
                    text!(kx + cell_w * 0.4, ky + 6.0, WHITE, "{}", ch);
                }
            }
        }
    }
}
