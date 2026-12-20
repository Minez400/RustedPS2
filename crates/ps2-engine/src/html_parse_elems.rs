//! HTML5 `<head>` metadata extraction and interactive element handlers
//! (`<form>`, `<input>`, `<button>`, `<a>`, `<img>`, `<ol>` prefixes) for `html_parse`.

use crate::css_lite::InlineStyle;
use crate::html::{BlockKind, HtmlDocument, HtmlImage, HtmlLink, MAX_HTML_IMAGES};
use crate::html_forms::{FormMethod, HtmlForm, HtmlInput, InputKind, MAX_HTML_FORMS, MAX_HTML_INPUTS};
use crate::html_parse::{parse_tag_name, ParseState};
use crate::html_util::{
    copy_attr_decoded, decode_html_char, extract_attr, find_bytes, find_closing_raw_tag,
    find_tag_end, format_image_placeholder, has_bool_attr, parse_attr_u16, trim_ws,
};

pub(crate) fn extract_head_metadata<const ML: usize, const MK: usize>(
    doc: &mut HtmlDocument<ML, MK>,
    html: &[u8],
) {
    let mut i = 0usize;
    let mut in_title = false;
    while i < html.len() {
        if html[i] == b'<' {
            if html[i..].starts_with(b"<!--") {
                if let Some(end) = find_bytes(&html[i + 4..], b"-->") {
                    i += 4 + end + 3;
                    continue;
                }
                break;
            }
            let Some(close) = find_tag_end(&html[i + 1..]) else {
                break;
            };
            let tag_trim = trim_ws(&html[i + 1..i + 1 + close]);
            i += close + 2;
            let Some((is_close, name)) = parse_tag_name(tag_trim) else {
                continue;
            };
            let self_closing = !is_close && tag_trim.ends_with(b"/");
            if !is_close && !self_closing {
                for raw_skip in [b"script".as_slice(), b"style".as_slice()] {
                    if name.eq_ignore_ascii_case(raw_skip) {
                        if let Some(after) = find_closing_raw_tag(&html[i..], raw_skip) {
                            i += after;
                        } else {
                            i = html.len();
                        }
                        break;
                    }
                }
            }
            if name.eq_ignore_ascii_case(b"title") {
                in_title = !is_close && !self_closing;
            } else if !is_close && name.eq_ignore_ascii_case(b"base") && doc.base_href_len == 0 {
                if let Some(href) = extract_attr(tag_trim, b"href") {
                    doc.base_href_len = copy_attr_decoded(href, &mut doc.base_href) as u8;
                }
            } else if !is_close && name.eq_ignore_ascii_case(b"meta") && doc.meta_refresh_url_len == 0 {
                if let Some(he) = extract_attr(tag_trim, b"http-equiv") {
                    if he.eq_ignore_ascii_case(b"refresh") {
                        if let Some(content) = extract_attr(tag_trim, b"content") {
                            if let Some(u) = parse_meta_refresh_url(content) {
                                doc.meta_refresh_url_len =
                                    copy_attr_decoded(u, &mut doc.meta_refresh_url) as u8;
                            }
                        }
                    }
                }
            } else if !is_close && name.eq_ignore_ascii_case(b"body") && doc.title_len > 0 {
                break;
            }
            continue;
        }
        if in_title {
            let (ch_opt, adv) = decode_html_char(&html[i..]);
            i += adv;
            if let Some(ch) = ch_opt {
                let is_ws = matches!(ch, ' ' | '\t' | '\r' | '\n');
                let t_ch = if is_ws { ' ' } else { ch };
                let tl = doc.title_len as usize;
                let allow_ws = tl > 0 && doc.title[tl - 1] != b' ';
                if !is_ws || allow_ws {
                    let mut enc = [0u8; 4];
                    let s = t_ch.encode_utf8(&mut enc);
                    if tl + s.len() <= doc.title.len() {
                        doc.title[tl..tl + s.len()].copy_from_slice(s.as_bytes());
                        doc.title_len += s.len() as u8;
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    while doc.title_len > 0 && doc.title[doc.title_len as usize - 1] == b' ' {
        doc.title_len -= 1;
    }
}

fn parse_meta_refresh_url(content: &[u8]) -> Option<&[u8]> {
    for part in content.split(|&b| b == b';') {
        let p = trim_ws(part);
        if p.len() >= 4 && p[..3].eq_ignore_ascii_case(b"url") {
            let rest = trim_ws(&p[3..]);
            if let Some(after_eq) = rest.strip_prefix(b"=") {
                let mut u = trim_ws(after_eq);
                if u.len() >= 2
                    && ((u[0] == b'\'' && u[u.len() - 1] == b'\'')
                        || (u[0] == b'"' && u[u.len() - 1] == b'"'))
                {
                    u = &u[1..u.len() - 1];
                }
                if !u.is_empty() {
                    return Some(u);
                }
            }
        }
    }
    None
}

pub(crate) fn push_ol_prefix(st: &mut ParseState, mut n: u16) {
    let mut digits = [0u8; 6];
    let mut len = 0usize;
    if n == 0 {
        digits[0] = b'0';
        len = 1;
    } else {
        while n > 0 && len < digits.len() {
            digits[len] = b'0' + (n % 10) as u8;
            n /= 10;
            len += 1;
        }
        digits[..len].reverse();
    }
    st.push_ascii_prefix(&digits[..len]);
    st.push_ascii_prefix(b". ");
}

pub(crate) fn handle_form<const ML: usize, const MK: usize>(
    doc: &mut HtmlDocument<ML, MK>,
    st: &mut ParseState,
    is_close: bool,
    tag_trim: &[u8],
) {
    st.flush(doc);
    if is_close || doc.form_count >= MAX_HTML_FORMS {
        st.cur_form = None;
        return;
    }
    let idx = doc.form_count;
    let mut f = HtmlForm::EMPTY;
    if let Some(act) = extract_attr(tag_trim, b"action") {
        f.action_len = copy_attr_decoded(act, &mut f.action) as u8;
    }
    if let Some(m) = extract_attr(tag_trim, b"method") {
        if m.eq_ignore_ascii_case(b"post") {
            f.method = FormMethod::Post;
        }
    }
    doc.forms[idx] = f;
    doc.form_count += 1;
    st.cur_form = Some(idx as u8);
}

pub(crate) fn handle_input<const ML: usize, const MK: usize>(
    doc: &mut HtmlDocument<ML, MK>,
    st: &mut ParseState,
    tag_trim: &[u8],
) {
    if doc.input_count >= MAX_HTML_INPUTS {
        return;
    }
    let form_idx = match st.cur_form {
        Some(f) => f,
        None => {
            if doc.form_count < MAX_HTML_FORMS {
                let idx = doc.form_count;
                doc.forms[idx] = HtmlForm::EMPTY;
                doc.form_count += 1;
                st.cur_form = Some(idx as u8);
                idx as u8
            } else {
                return;
            }
        }
    };

    let kind = match extract_attr(tag_trim, b"type") {
        Some(t) if t.eq_ignore_ascii_case(b"hidden") => InputKind::Hidden,
        Some(t) if t.eq_ignore_ascii_case(b"search") => InputKind::Search,
        Some(t) if t.eq_ignore_ascii_case(b"password") => InputKind::Password,
        Some(t) if t.eq_ignore_ascii_case(b"checkbox") => InputKind::Checkbox,
        Some(t) if t.eq_ignore_ascii_case(b"submit") || t.eq_ignore_ascii_case(b"button") => {
            InputKind::Submit
        }
        Some(t) if t.eq_ignore_ascii_case(b"radio") || t.eq_ignore_ascii_case(b"file") => return,
        _ => InputKind::Text,
    };

    let mut inp = HtmlInput::EMPTY;
    inp.form_idx = form_idx;
    inp.kind = kind;
    inp.checked = has_bool_attr(tag_trim, b"checked");
    if let Some(name) = extract_attr(tag_trim, b"name") {
        inp.name_len = copy_attr_decoded(name, &mut inp.name) as u8;
    }
    if let Some(val) = extract_attr(tag_trim, b"value") {
        inp.value_len = copy_attr_decoded(val, &mut inp.value) as u8;
    }
    if let Some(ph) = extract_attr(tag_trim, b"placeholder") {
        inp.placeholder_len = copy_attr_decoded(ph, &mut inp.placeholder) as u8;
    }

    let idx = doc.input_count;
    if kind == InputKind::Hidden {
        doc.inputs[idx] = inp;
        doc.input_count += 1;
        return;
    }

    st.flush(doc);
    if doc.line_count >= ML {
        return;
    }
    inp.line_idx = doc.line_count as u16;
    doc.inputs[idx] = inp;
    doc.input_count += 1;

    let mut lbl = [0u8; 96];
    let n = format_input_label(&inp, &mut lbl);
    let bkind = if kind == InputKind::Submit {
        BlockKind::SubmitButton
    } else {
        BlockKind::InputField
    };
    doc.push_line_styled(bkind, &lbl[..n], None, None, Some(idx as u8), InlineStyle::default());
}

pub(crate) fn handle_button<const ML: usize, const MK: usize>(
    doc: &mut HtmlDocument<ML, MK>,
    st: &mut ParseState,
    tag_trim: &[u8],
) {
    let Some(form_idx) = st.cur_form else {
        return;
    };
    if let Some(t) = extract_attr(tag_trim, b"type") {
        if !t.eq_ignore_ascii_case(b"submit") {
            return;
        }
    }
    if doc.input_count >= MAX_HTML_INPUTS {
        return;
    }
    st.flush(doc);
    if doc.line_count >= ML {
        return;
    }
    let idx = doc.input_count;
    let mut inp = HtmlInput::EMPTY;
    inp.form_idx = form_idx;
    inp.kind = InputKind::Submit;
    inp.line_idx = doc.line_count as u16;
    if let Some(val) = extract_attr(tag_trim, b"value") {
        inp.value_len = copy_attr_decoded(val, &mut inp.value) as u8;
    } else {
        inp.set_value("Enviar");
    }
    doc.inputs[idx] = inp;
    doc.input_count += 1;
    let mut lbl = [0u8; 96];
    let n = format_input_label(&inp, &mut lbl);
    doc.push_line_styled(
        BlockKind::SubmitButton,
        &lbl[..n],
        None,
        None,
        Some(idx as u8),
        InlineStyle::default(),
    );
}

fn format_input_label(inp: &HtmlInput, out: &mut [u8; 96]) -> usize {
    let txt: &[u8] = match inp.kind {
        InputKind::Submit => {
            if inp.value_len > 0 {
                &inp.value[..inp.value_len as usize]
            } else {
                b"Enviar"
            }
        }
        InputKind::Checkbox => {
            if inp.checked { b"[x] Opcao" } else { b"[ ] Opcao" }
        }
        _ => {
            if inp.value_len > 0 {
                &inp.value[..inp.value_len as usize]
            } else if inp.placeholder_len > 0 {
                &inp.placeholder[..inp.placeholder_len as usize]
            } else if inp.name_len > 0 {
                &inp.name[..inp.name_len as usize]
            } else {
                b"Digitar..."
            }
        }
    };
    let n = txt.len().min(out.len());
    out[..n].copy_from_slice(&txt[..n]);
    n
}

pub(crate) fn handle_anchor<const ML: usize, const MK: usize>(
    doc: &mut HtmlDocument<ML, MK>,
    st: &mut ParseState,
    is_close: bool,
    tag_trim: &[u8],
) {
    if !is_close {
        if let Some(href) = extract_attr(tag_trim, b"href") {
            if st.is_orphan_bullet() {
                st.clear_line_buf();
            } else {
                st.flush(doc);
            }
            if doc.link_count < MK && doc.line_count < ML {
                let idx = doc.link_count;
                let mut lk = HtmlLink::EMPTY;
                lk.href_len = copy_attr_decoded(href, &mut lk.href) as u8;
                lk.line_idx = doc.line_count as u16;
                doc.links[idx] = lk;
                doc.link_count += 1;
                st.cur_link = Some(idx as u16);
                st.cur_kind = BlockKind::Link;
                st.push_ascii_prefix(b"[");
            }
        }
    } else if let Some(lk_idx) = st.cur_link {
        if st.cur_len > 0 && !st.is_only_open_bracket() {
            if st.cur_len < st.cur.len() {
                st.cur[st.cur_len] = b']';
                st.cur_len += 1;
                st.cur_cols += 1;
            }
            st.cur_kind = BlockKind::Link;
            st.flush(doc);
        } else {
            st.clear_line_buf();
            // Roll back empty `<a></a>` links that produced neither text nor image lines.
            let idx = lk_idx as usize;
            if idx + 1 == doc.link_count
                && doc.links[idx].label_len == 0
                && doc.line_count == doc.links[idx].line_idx as usize
            {
                doc.link_count -= 1;
            }
        }
        st.cur_link = None;
        st.cur_kind = BlockKind::Paragraph;
    }
}

pub(crate) fn handle_img<const ML: usize, const MK: usize>(
    doc: &mut HtmlDocument<ML, MK>,
    st: &mut ParseState,
    tag_trim: &[u8],
) {
    // Discard 1x1 / 0px tracking pixels cleanly.
    let w_attr = extract_attr(tag_trim, b"width").and_then(parse_attr_u16);
    let h_attr = extract_attr(tag_trim, b"height").and_then(parse_attr_u16);
    if w_attr == Some(0) || h_attr == Some(0) || (w_attr == Some(1) && h_attr == Some(1)) {
        return;
    }

    // Support lazy-loaded `data-src` / `data-lazy-src` when `src` is missing or a `data:` placeholder.
    let raw_src = match extract_attr(tag_trim, b"src") {
        Some(s) if {
            let t = trim_ws(s);
            !t.is_empty() && !(t.len() >= 5 && t[..5].eq_ignore_ascii_case(b"data:"))
        } =>
        {
            s
        }
        fallback => extract_attr(tag_trim, b"data-src")
            .or_else(|| extract_attr(tag_trim, b"data-lazy-src"))
            .or(fallback)
            .unwrap_or(b""),
    };
    let mut img = HtmlImage::EMPTY;
    let slen = copy_attr_decoded(raw_src, &mut img.src);
    if slen == 0 {
        return;
    }
    img.src_len = slen as u8;
    if let Some(raw_alt) = extract_attr(tag_trim, b"alt") {
        img.alt_len = copy_attr_decoded(raw_alt, &mut img.alt) as u8;
    }

    if st.cur_link.is_some() && st.is_only_open_bracket() {
        st.clear_line_buf();
    } else {
        st.flush(doc);
    }

    if doc.image_count >= MAX_HTML_IMAGES || doc.line_count >= ML {
        return;
    }
    let img_idx = doc.image_count;
    img.line_idx = doc.line_count as u16;
    img.row_span = 1;
    img.link_idx = st.cur_link;
    doc.images[img_idx] = img;
    doc.image_count += 1;

    if let Some(lk_idx) = st.cur_link {
        let lk = &mut doc.links[lk_idx as usize];
        if lk.label_len == 0 {
            let src_lbl = if img.alt_len > 0 {
                &img.alt[..img.alt_len as usize]
            } else {
                &img.src[..img.src_len as usize]
            };
            let mut n = src_lbl.len().min(lk.label.len());
            while n > 0 && n < src_lbl.len() && (src_lbl[n] & 0xC0) == 0x80 {
                n -= 1;
            }
            lk.label[..n].copy_from_slice(&src_lbl[..n]);
            lk.label_len = n as u8;
        }
    }

    let mut placeholder = [0u8; 96];
    let plen = format_image_placeholder(
        &img.alt[..img.alt_len as usize],
        &img.src[..img.src_len as usize],
        &mut placeholder,
    );
    doc.push_line_styled(
        BlockKind::Image,
        &placeholder[..plen],
        st.cur_link,
        Some(img_idx as u8),
        None,
        InlineStyle::default(),
    );
}
