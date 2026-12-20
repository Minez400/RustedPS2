//! HTML5 document viewport renderer (headings, quotes, tables, forms, CSS-Lite colors/align,
//! inline `PSMCT16` images, and smooth scrollbar) for `ps2-browser`.

use ps2::draw::Draw;
use ps2::prelude::*;
use ps2::raw::engine::css_lite::TextAlign as CssAlign;
use ps2::raw::engine::html::BlockKind;
use ps2::raw::engine::html_forms::InputKind;

use crate::browser::BrowserState;
use crate::images;
use crate::ui::{clip_prefix_utf8, draw_pill};
use crate::ui_layout::{doc_line_rect, visible_doc_rows, HitTarget, LINE_HEIGHT};

fn draw_doc_text(font: FontHandle, x: f32, y: f32, align: TextAlign, color: Rgba32, s: &str) {
    ps2::frame(|app| {
        app.draw_font_text_styled(
            font,
            x,
            y,
            TextStyle {
                scale: 1.0,
                align,
                color,
                shadow: false,
                outline: None,
            },
            s,
        );
    });
}

pub fn draw_web_document(st: &BrowserState, hover: HitTarget, x: f32, y: f32, w: f32, h: f32) {
    let light = st.light_page_theme;
    let page_bg = if light { rgb(246, 248, 252) } else { rgb(15, 21, 34) };
    let header_bg = if light { rgb(232, 238, 248) } else { rgb(22, 31, 48) };
    let divider = if light { rgb(206, 216, 232) } else { rgb(44, 62, 92) };
    let ink = if light { rgb(28, 38, 56) } else { rgb(226, 234, 246) };
    let h1_col = if light { rgb(18, 56, 122) } else { rgb(104, 212, 255) };
    let h2_col = if light { rgb(30, 92, 182) } else { rgb(250, 214, 96) };
    let link_col = if light { rgb(14, 96, 218) } else { rgb(104, 198, 255) };
    let link_ul = if light { rgb(14, 96, 218) } else { rgb(104, 198, 255) };
    let link_sel_bg = if light { rgb(214, 232, 255) } else { rgb(32, 68, 122) };
    let code_bg = if light { rgb(228, 235, 246) } else { rgb(10, 14, 24) };
    let code_col = if light { rgb(20, 118, 76) } else { rgb(98, 234, 152) };
    let quote_bg = if light { rgb(236, 242, 250) } else { rgb(20, 30, 48) };
    let quote_col = if light { rgb(66, 84, 112) } else { rgb(180, 200, 228) };
    let table_bg = if light { rgb(236, 240, 248) } else { rgb(20, 28, 44) };
    let meta_col = if light { rgb(56, 74, 102) } else { rgb(172, 192, 220) };

    Draw::rect(x, y, w, h, page_bg);

    // Compact document title & telemetry strip
    Draw::rect(x, y, w, 19.0, header_bg);
    Draw::rect(x, y + 19.0, w, 1.0, divider);
    let tab = st.active();
    let title = clip_prefix_utf8(tab.tab_label(), 52);
    text!(x + 14.0, y + 5.0, h1_col, "{}", title);
    let cur_row = (tab.scroll + 1).min(tab.doc.line_count.max(1));
    let tot_rows = tab.doc.line_count.max(1);
    let reader_tag = if st.reader_mode { "[L] " } else { "" };
    if tab.doc.image_count > 0 {
        let loaded_imgs = st.images.loaded_count(st.active_slot());
        let busy = if st.images.is_busy_for(st.active_slot()) { "..." } else { "" };
        text_right!(
            x + w - 18.0,
            y + 5.0,
            meta_col,
            "{}Links: {} - Img: {}/{}{} - {}/{}",
            reader_tag,
            tab.doc.link_count,
            loaded_imgs,
            tab.doc.image_count,
            busy,
            cur_row,
            tot_rows
        );
    } else {
        text_right!(
            x + w - 18.0,
            y + 5.0,
            meta_col,
            "{}Links: {} - {}/{}",
            reader_tag,
            tab.doc.link_count,
            cur_row,
            tot_rows
        );
    }

    let font = st.doc_font;
    let y_pad = if font == FontHandle::DEFAULT { 3.0 } else { 0.5 };
    let vis = visible_doc_rows(h);
    let end = (tab.scroll + vis).min(tab.doc.line_count);
    for (row, idx) in (tab.scroll..end).enumerate() {
        let line = &tab.doc.lines[idx];
        let lr = doc_line_rect(row, w);
        let ly = lr.y + y_pad;

        if let Some([r, g, b]) = line.bg {
            Draw::rect(lr.x - 2.0, lr.y, lr.w + 4.0, LINE_HEIGHT - 1.0, rgb(r, g, b));
        }

        let css_ink = line.fg.map(|[r, g, b]| rgb(r, g, b));
        let draw_aligned = |base_x: f32, col: Rgba32, s: &str| match line.align {
            CssAlign::Center => draw_doc_text(font, lr.x + lr.w * 0.5, ly, TextAlign::Center, col, s),
            CssAlign::Right => draw_doc_text(font, lr.x + lr.w - 4.0, ly, TextAlign::Right, col, s),
            CssAlign::Left => draw_doc_text(font, base_x, ly, TextAlign::Left, col, s),
        };

        match line.kind {
            BlockKind::Heading1 => {
                Draw::rect(lr.x - 4.0, lr.y + 2.0, 3.0, 12.0, rgb(32, 126, 238));
                draw_aligned(lr.x + 4.0, css_ink.unwrap_or(h1_col), line.as_str());
            }
            BlockKind::Heading2 => {
                draw_aligned(lr.x, css_ink.unwrap_or(h2_col), line.as_str());
            }
            BlockKind::Rule => {
                Draw::rect(lr.x, lr.y + 8.0, lr.w, 1.0, divider);
            }
            BlockKind::ListItem => {
                draw_aligned(lr.x + 8.0, css_ink.unwrap_or(ink), line.as_str());
            }
            BlockKind::Quote => {
                Draw::rect(lr.x, lr.y, lr.w, LINE_HEIGHT - 1.0, quote_bg);
                Draw::rect(lr.x, lr.y, 3.0, LINE_HEIGHT - 1.0, rgb(72, 148, 224));
                draw_aligned(lr.x + 8.0, css_ink.unwrap_or(quote_col), line.as_str());
            }
            BlockKind::TableRow => {
                if idx.is_multiple_of(2) {
                    Draw::rect(lr.x - 2.0, lr.y, lr.w + 4.0, LINE_HEIGHT - 1.0, table_bg);
                }
                Draw::rect(lr.x - 2.0, lr.y + LINE_HEIGHT - 2.0, lr.w + 4.0, 1.0, divider);
                draw_aligned(lr.x + 4.0, css_ink.unwrap_or(ink), line.as_str());
            }
            BlockKind::Code => {
                Draw::rect(lr.x - 2.0, lr.y, lr.w + 4.0, LINE_HEIGHT - 2.0, code_bg);
                text!(font, lr.x + 4.0, ly, code_col, "{}", line.as_str());
            }
            BlockKind::InputField => {
                let inp_id = line.input_idx.unwrap_or(0) as usize;
                let is_hov = hover == HitTarget::FormInput(inp_id);
                let box_w = (lr.w * 0.68).clamp(180.0, 380.0);
                let box_bg = if light { WHITE } else { rgb(24, 34, 52) };
                let box_bd = if is_hov { rgb(36, 152, 255) } else { divider };
                Draw::rect(lr.x, lr.y, box_w, LINE_HEIGHT - 1.0, box_bg);
                Draw::rect_outline(
                    lr.x,
                    lr.y,
                    box_w,
                    LINE_HEIGHT - 1.0,
                    if is_hov { 2.0 } else { 1.0 },
                    box_bd,
                );
                let inp = tab.doc.inputs.get(inp_id);
                let is_pwd = inp.is_some_and(|i| i.kind == InputKind::Password && i.value_len > 0);
                let val_txt = if is_pwd { "********" } else { line.as_str() };
                let txt_col = if light { rgb(24, 34, 52) } else { WHITE };
                text!(font, lr.x + 6.0, ly, txt_col, "{}", clip_prefix_utf8(val_txt, 48));
            }
            BlockKind::SubmitButton => {
                let inp_id = line.input_idx.unwrap_or(0) as usize;
                let is_hov = hover == HitTarget::FormSubmit(inp_id);
                let s = line.as_str();
                let (tw, _) = measure_text(font, 1.0, s);
                let bw = (tw + 24.0).clamp(84.0, 220.0);
                let btn_bg = if is_hov { rgb(42, 134, 245) } else { rgb(28, 102, 198) };
                draw_pill(lr.x, lr.y, bw, LINE_HEIGHT - 1.0, btn_bg);
                draw_doc_text(font, lr.x + bw * 0.5, ly, TextAlign::Center, WHITE, s);
            }
            BlockKind::Link => {
                let lk_id = line.link_idx.unwrap_or(0) as usize;
                let is_hov = hover == HitTarget::DocLink(lk_id);
                let is_focused = lk_id == tab.selected_link;
                if is_hov || is_focused {
                    draw_pill(lr.x - 4.0, lr.y, lr.w + 6.0, LINE_HEIGHT - 1.0, link_sel_bg);
                    Draw::rect_outline(
                        lr.x - 4.0,
                        lr.y,
                        lr.w + 6.0,
                        LINE_HEIGHT - 1.0,
                        1.0,
                        if is_hov { rgb(36, 136, 245) } else { rgb(120, 174, 242) },
                    );
                }
                let s = line.as_str();
                text!(font, lr.x + 2.0, ly, css_ink.unwrap_or(link_col), "{}", s);
                let (tw, _) = measure_text(font, 1.0, s);
                let uw = tw.min(lr.w - 4.0);
                let ul_y = if font == FontHandle::DEFAULT { ly + 9.0 } else { lr.y + LINE_HEIGHT - 1.5 };
                Draw::rect(lr.x + 2.0, ul_y, uw, 1.0, link_ul);
            }
            BlockKind::Image => {}
            BlockKind::Paragraph => {
                draw_aligned(lr.x, css_ink.unwrap_or(ink), line.as_str());
            }
        }
    }

    images::draw_document_images(st, hover, x, y, w, h);

    if tab.doc.line_count > vis {
        let track_y = y + 22.0;
        let track_h = h - 26.0;
        let thumb_h = ((vis as f32 / tab.doc.line_count as f32) * track_h).clamp(20.0, track_h);
        let max_s = (tab.doc.line_count - vis).max(1) as f32;
        let thumb_y = track_y + (tab.scroll as f32 / max_s) * (track_h - thumb_h);
        Draw::rect(
            x + w - 10.0,
            track_y,
            6.0,
            track_h,
            if light { rgb(220, 228, 240) } else { rgb(24, 34, 52) },
        );
        draw_pill(x + w - 10.0, thumb_y, 6.0, thumb_h, rgb(64, 152, 244));
    }
}
