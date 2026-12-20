//! Fullscreen & windowed preview renderer (`Text` with UTF-8 normalization, `16B Hex+ASCII`, `Save`, `ELF`/`CNF`).

use ps2::prelude::*;

use crate::browser::BrowserApp;
use crate::encoding::{decode_display_ascii, strip_utf8_bom};
use crate::ui_theme::{clip_text, draw_scrollbar, BORDER_ACCENT, BORDER_DIM, MODAL_BG};

const ROW_H: f32 = 17.0;

pub fn render_preview(app: &mut BrowserApp, w: f32, h: f32) {
    let pv = &mut app.preview;
    let (mx, my, mw, mh) = if pv.fullscreen {
        (0.0, 0.0, w, h)
    } else {
        (26.0, 26.0, w - 52.0, h - 52.0)
    };
    draw_panel(mx, my, mw, mh, MODAL_BG, CYAN);

    let mode = if pv.save_len > 0 {
        app.i18n.t(crate::i18n::TextId::PreviewModeSave)
    } else if pv.hex_mode {
        "HEX+ASCII"
    } else {
        app.i18n.t(crate::i18n::TextId::PreviewModeText)
    };
    let win_tag = if pv.fullscreen { "" } else { " [JAN]" };
    text_shadow!(
        mx + 14.0,
        my + 10.0,
        CYAN,
        "[{}]{}  {}",
        mode,
        win_tag,
        clip_text(pv.title_str(), 28)
    );
    text!(
        mx + mw - 236.0,
        my + 10.0,
        GRAY,
        "OFF 0x{:X} / {} B",
        pv.page_offset,
        pv.total_size
    );
    draw_rect(mx + 10.0, my + 28.0, mw - 20.0, 1.0, BORDER_ACCENT);

    let mut content_y = my + 34.0;
    let mut bottom_reserve = 30.0;
    if pv.info_len > 0 && pv.save_len == 0 {
        draw_rect(mx + 12.0, content_y - 2.0, mw - 24.0, 18.0, rgba(24, 40, 68, 0x80));
        text!(mx + 16.0, content_y + 2.0, YELLOW, "{}", clip_text(pv.info_banner_str(), 88));
        content_y += 22.0;
        bottom_reserve += 22.0;
    }

    let vis_rows = (((mh - 36.0 - bottom_reserve) / ROW_H) as usize).max(6);
    pv.last_vis_rows = vis_rows;

    if pv.save_len > 0 {
        text!(mx + 18.0, content_y + 22.0, GREEN, "{}", app.i18n.t(crate::i18n::TextId::SaveTitleLabel));
        text_shadow!(mx + 18.0, content_y + 46.0, WHITE, "{}", pv.save_title_str());
        text!(mx + 18.0, content_y + 82.0, GRAY, "{}", app.i18n.t(crate::i18n::TextId::SaveOpenHint));
    } else {
        let bytes = &pv.data[..pv.data_len];
        if pv.hex_mode {
            draw_hex_rows(mx + 14.0, content_y, vis_rows, pv.page_offset, pv.line_scroll, bytes);
            draw_scrollbar(
                mx + mw - 12.0,
                content_y,
                (vis_rows as f32) * ROW_H,
                pv.line_scroll,
                pv.hex_row_count(),
                vis_rows,
                CYAN,
            );
        } else {
            let max_cols = (((mw - 42.0) / 6.0) as usize).clamp(48, 128);
            draw_text_rows(mx + 14.0, content_y, vis_rows, max_cols, pv.line_scroll, bytes);
            draw_scrollbar(
                mx + mw - 12.0,
                content_y,
                (vis_rows as f32) * ROW_H,
                pv.line_scroll,
                pv.text_line_count(),
                vis_rows,
                CYAN,
            );
        }
    }

    draw_rect(mx + 10.0, my + mh - 28.0, mw - 20.0, 1.0, BORDER_DIM);
    let hint = if pv.save_len > 0 {
        app.i18n.t(crate::i18n::TextId::PreviewHintSave)
    } else {
        app.i18n.t(crate::i18n::TextId::PreviewHintMain)
    };
    text!(mx + 14.0, my + mh - 19.0, YELLOW, "{}", clip_text(hint, 98));
}

fn draw_hex_rows(
    x: f32,
    y: f32,
    vis_rows: usize,
    base_off: u64,
    line_scroll: usize,
    bytes: &[u8],
) {
    for slot in 0..vis_rows {
        let row = line_scroll + slot;
        let start = row * 16;
        if start >= bytes.len() {
            break;
        }
        let end = (start + 16).min(bytes.len());
        let addr = (base_off + start as u64) as u32;
        let mut line = [b' '; 78];
        write_hex_u32(&mut line[0..8], addr);
        line[8] = b':';
        for col in 0..(end - start) {
            let b = bytes[start + col];
            let p = 10 + col * 3 + usize::from(col >= 8);
            write_hex(&mut line[p..p + 2], b);
            line[60 + col] = if (0x20..=0x7E).contains(&b) { b } else { b'.' };
        }
        let s = core::str::from_utf8(&line).unwrap_or("");
        text!(x, y + (slot as f32) * ROW_H, WHITE, "{}", s);
    }
}

fn draw_text_rows(
    x: f32,
    y: f32,
    vis_rows: usize,
    max_cols: usize,
    line_scroll: usize,
    raw_bytes: &[u8],
) {
    let bytes = strip_utf8_bom(raw_bytes);
    let mut line_idx = 0usize;
    let mut pos = 0usize;
    while line_idx < line_scroll && pos < bytes.len() {
        if bytes[pos] == b'\n' {
            line_idx += 1;
        }
        pos += 1;
    }

    let mut row = 0usize;
    while row < vis_rows && pos < bytes.len() {
        let start = pos;
        while pos < bytes.len() && bytes[pos] != b'\n' {
            pos += 1;
        }
        let mut line_slice = &bytes[start..pos];
        if line_slice.ends_with(b"\r") {
            line_slice = &line_slice[..line_slice.len() - 1];
        }
        if pos < bytes.len() && bytes[pos] == b'\n' {
            pos += 1;
        }
        let mut disp = [b' '; 128];
        let n = decode_display_ascii(line_slice, &mut disp[..max_cols.min(128)]);
        let s = core::str::from_utf8(&disp[..n]).unwrap_or("");
        text!(x, y + (row as f32) * ROW_H, WHITE, "{}", s);
        row += 1;
    }
}

#[inline]
fn write_hex(dst: &mut [u8], b: u8) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    dst[0] = HEX[(b >> 4) as usize];
    dst[1] = HEX[(b & 0x0F) as usize];
}

fn write_hex_u32(dst: &mut [u8], val: u32) {
    write_hex(&mut dst[0..2], (val >> 24) as u8);
    write_hex(&mut dst[2..4], (val >> 16) as u8);
    write_hex(&mut dst[4..6], (val >> 8) as u8);
    write_hex(&mut dst[6..8], val as u8);
}
