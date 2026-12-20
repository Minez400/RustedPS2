//! Streaming zero-allocation HTML5 parser with CSS-Lite, forms, tables, quotes,
//! ordered lists, `<meta refresh>`, `<base href>`, tracker filtering, and Reader Mode.

use crate::css_lite::{parse_inline_style, InlineStyle};
use crate::html::{BlockKind, HtmlDocument};
use crate::html_parse_elems::{
    extract_head_metadata, handle_anchor, handle_button, handle_form, handle_img, handle_input,
    push_ol_prefix,
};
use crate::html_reader::extract_main_slice;
use crate::html_util::{
    decode_html_char, extract_attr, find_bytes, find_closing_raw_tag, find_tag_end, has_bool_attr,
    trim_ws,
};

pub(crate) struct ParseState {
    pub cols: usize,
    pub reader_mode: bool,
    pub in_title: bool,
    pub skip_tag: Option<&'static [u8]>,
    pub hidden_depth: u16,
    pub hidden_tag: [u8; 16],
    pub hidden_tag_len: u8,
    pub cur_kind: BlockKind,
    pub cur_style: InlineStyle,
    pub cur_link: Option<u16>,
    pub cur_form: Option<u8>,
    pub ol_counter: Option<u16>,
    pub table_cell_count: u8,
    pub cur: [u8; 96],
    pub cur_len: usize,
    pub cur_cols: usize,
    pub last_was_space: bool,
}

impl ParseState {
    fn new(cols: usize, reader_mode: bool) -> Self {
        Self {
            cols,
            reader_mode,
            in_title: false,
            skip_tag: None,
            hidden_depth: 0,
            hidden_tag: [0; 16],
            hidden_tag_len: 0,
            cur_kind: BlockKind::Paragraph,
            cur_style: InlineStyle::default(),
            cur_link: None,
            cur_form: None,
            ol_counter: None,
            table_cell_count: 0,
            cur: [0; 96],
            cur_len: 0,
            cur_cols: 0,
            last_was_space: true,
        }
    }

    #[inline]
    pub(crate) fn clear_line_buf(&mut self) {
        self.cur_len = 0;
        self.cur_cols = 0;
    }

    #[inline]
    pub(crate) fn is_orphan_bullet(&self) -> bool {
        self.cur_kind == BlockKind::ListItem
            && self.cur_len == 2
            && self.cur[0] == b'-'
            && self.cur[1] == b' '
    }

    #[inline]
    pub(crate) fn is_only_open_bracket(&self) -> bool {
        self.cur_len == 1 && self.cur[0] == b'['
    }

    pub(crate) fn flush<const ML: usize, const MK: usize>(&mut self, doc: &mut HtmlDocument<ML, MK>) {
        while self.cur_len > 0 && self.cur[self.cur_len - 1] == b' ' {
            self.cur_len -= 1;
            self.cur_cols = self.cur_cols.saturating_sub(1);
        }
        if self.cur_len > 0 {
            doc.push_line_styled(
                self.cur_kind,
                &self.cur[..self.cur_len],
                self.cur_link,
                None,
                None,
                self.cur_style,
            );
            self.clear_line_buf();
        }
    }

    pub(crate) fn push_ascii_prefix(&mut self, s: &[u8]) {
        for &b in s {
            if self.cur_len < self.cur.len() {
                self.cur[self.cur_len] = b;
                self.cur_len += 1;
                self.cur_cols += 1;
            }
        }
    }
}

/// Parses `(is_close, tag_name)` from a trimmed HTML tag interior (excluding `<` and `>`).
pub(crate) fn parse_tag_name(tag_trim: &[u8]) -> Option<(bool, &[u8])> {
    if tag_trim.is_empty() || tag_trim[0] == b'!' || tag_trim[0] == b'?' {
        return None;
    }
    let is_close = tag_trim[0] == b'/';
    let ns = usize::from(is_close);
    let ne = tag_trim[ns..]
        .iter()
        .position(|&b| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'/'))
        .map(|p| ns + p)
        .unwrap_or(tag_trim.len());
    Some((is_close, &tag_trim[ns..ne]))
}

fn is_void_tag(name: &[u8]) -> bool {
    const VOIDS: &[&[u8]] = &[
        b"area", b"base", b"br", b"col", b"embed", b"hr", b"img", b"input", b"link", b"meta",
        b"param", b"source", b"track", b"wbr",
    ];
    VOIDS.iter().any(|v| name.eq_ignore_ascii_case(v))
}

fn is_reader_clutter_tag(name: &[u8]) -> bool {
    name.eq_ignore_ascii_case(b"nav")
        || name.eq_ignore_ascii_case(b"header")
        || name.eq_ignore_ascii_case(b"footer")
        || name.eq_ignore_ascii_case(b"aside")
}

pub(crate) fn parse_html_into<const ML: usize, const MK: usize>(
    doc: &mut HtmlDocument<ML, MK>,
    full_html: &[u8],
    max_cols: usize,
    reader_mode: bool,
) {
    doc.clear();
    extract_head_metadata(doc, full_html);

    let html = if reader_mode {
        extract_main_slice(full_html)
    } else {
        full_html
    };

    let mut st = ParseState::new(max_cols.clamp(24, 94), reader_mode);
    let mut i = 0usize;

    while i < html.len() && doc.line_count < ML {
        if let Some(skip) = st.skip_tag {
            if let Some(after_close) = find_closing_raw_tag(&html[i..], skip) {
                i += after_close;
                st.skip_tag = None;
                continue;
            }
            break;
        }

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
            let tag_raw = &html[i + 1..i + 1 + close];
            i += close + 2;
            handle_tag(doc, &mut st, tag_raw);
            continue;
        }

        let (ch_opt, adv) = decode_html_char(&html[i..]);
        i += adv;
        if st.hidden_depth > 0 || st.in_title {
            continue;
        }
        let Some(ch) = ch_opt else {
            continue;
        };

        if matches!(ch, ' ' | '\t' | '\r' | '\n') {
            if !st.last_was_space && st.cur_len > 0 && st.cur_cols < st.cols && st.cur_len < st.cur.len() {
                st.cur[st.cur_len] = b' ';
                st.cur_len += 1;
                st.cur_cols += 1;
                if let Some(lk_idx) = st.cur_link {
                    let lk = &mut doc.links[lk_idx as usize];
                    let ll = lk.label_len as usize;
                    if ll > 0 && ll < lk.label.len() {
                        lk.label[ll] = b' ';
                        lk.label_len += 1;
                    }
                }
            }
            st.last_was_space = true;
            continue;
        }
        st.last_was_space = false;

        let mut enc = [0u8; 4];
        let ch_bytes = ch.encode_utf8(&mut enc).as_bytes();
        if let Some(lk_idx) = st.cur_link {
            if st.cur_len == 0 {
                st.push_ascii_prefix(b"[");
            }
            let lk = &mut doc.links[lk_idx as usize];
            let ll = lk.label_len as usize;
            if ll + ch_bytes.len() <= lk.label.len() {
                lk.label[ll..ll + ch_bytes.len()].copy_from_slice(ch_bytes);
                lk.label_len += ch_bytes.len() as u8;
            }
        }

        if st.cur_cols >= st.cols || st.cur_len + ch_bytes.len() > st.cur.len() {
            wrap_and_flush(doc, &mut st);
        }
        if st.cur_len + ch_bytes.len() <= st.cur.len() {
            st.cur[st.cur_len..st.cur_len + ch_bytes.len()].copy_from_slice(ch_bytes);
            st.cur_len += ch_bytes.len();
            st.cur_cols += 1;
        }
    }

    st.flush(doc);
}

fn wrap_and_flush<const ML: usize, const MK: usize>(
    doc: &mut HtmlDocument<ML, MK>,
    st: &mut ParseState,
) {
    if let Some(sp) = st.cur[..st.cur_len].iter().rposition(|&b| b == b' ') {
        if sp > 8 {
            doc.push_line_styled(
                st.cur_kind,
                &st.cur[..sp],
                st.cur_link,
                None,
                None,
                st.cur_style,
            );
            let rem = st.cur_len - (sp + 1);
            st.cur.copy_within(sp + 1..st.cur_len, 0);
            st.cur_len = rem;
            st.cur_cols = core::str::from_utf8(&st.cur[..rem])
                .map(|s| s.chars().count())
                .unwrap_or(rem);
            return;
        }
    }
    st.flush(doc);
}

fn handle_tag<const ML: usize, const MK: usize>(
    doc: &mut HtmlDocument<ML, MK>,
    st: &mut ParseState,
    tag_raw: &[u8],
) {
    let tag_trim = trim_ws(tag_raw);
    let Some((is_close, name)) = parse_tag_name(tag_trim) else {
        return;
    };
    let self_closing = !is_close && tag_trim.ends_with(b"/");

    if !is_close {
        for raw_skip in [b"script".as_slice(), b"style".as_slice(), b"svg".as_slice()] {
            if name.eq_ignore_ascii_case(raw_skip) {
                if !self_closing {
                    st.skip_tag = Some(raw_skip);
                }
                return;
            }
        }
    }

    // Track hidden subtrees (`hidden`, `aria-hidden="true"`, `style="display:none"`, or Reader clutter)
    // by matching the root tag name so implicitly closed HTML5 tags (like `<p>`/`<li>`) cannot desync depth.
    if st.hidden_depth > 0 {
        let root_tag = &st.hidden_tag[..st.hidden_tag_len as usize];
        if !root_tag.is_empty() {
            if name.eq_ignore_ascii_case(root_tag) {
                if is_close {
                    st.hidden_depth = st.hidden_depth.saturating_sub(1);
                    if st.hidden_depth == 0 {
                        st.hidden_tag_len = 0;
                    }
                } else if !self_closing {
                    st.hidden_depth = st.hidden_depth.saturating_add(1);
                }
            }
        } else if is_close {
            st.hidden_depth = st.hidden_depth.saturating_sub(1);
        } else if !self_closing && !is_void_tag(name) {
            st.hidden_depth = st.hidden_depth.saturating_add(1);
        }
        return;
    }

    let style = if !is_close {
        extract_attr(tag_trim, b"style")
            .map(parse_inline_style)
            .unwrap_or_default()
    } else {
        InlineStyle::default()
    };

    if !is_close {
        let aria_hidden = extract_attr(tag_trim, b"aria-hidden")
            .is_some_and(|v| v.eq_ignore_ascii_case(b"true"));
        let is_hidden = style.hidden
            || has_bool_attr(tag_trim, b"hidden")
            || aria_hidden
            || (st.reader_mode && is_reader_clutter_tag(name));
        if is_hidden {
            if !self_closing && !is_void_tag(name) {
                st.hidden_depth = 1;
                let n = name.len().min(st.hidden_tag.len());
                st.hidden_tag[..n].copy_from_slice(&name[..n]);
                st.hidden_tag_len = n as u8;
            }
            return;
        }
    }

    if name.eq_ignore_ascii_case(b"title") {
        st.in_title = !is_close;
        return;
    }
    if name.eq_ignore_ascii_case(b"br") {
        st.flush(doc);
        st.last_was_space = true;
    } else if name.eq_ignore_ascii_case(b"hr") {
        st.flush(doc);
        st.cur_link = None;
        doc.push_line_styled(BlockKind::Rule, b"", None, None, None, InlineStyle::default());
        st.last_was_space = true;
    } else if !is_close && name.eq_ignore_ascii_case(b"img") {
        handle_img(doc, st, tag_trim);
        st.last_was_space = true;
    } else if name.eq_ignore_ascii_case(b"h1") {
        set_block_kind(doc, st, is_close, BlockKind::Heading1, style);
    } else if name.eq_ignore_ascii_case(b"h2")
        || name.eq_ignore_ascii_case(b"h3")
        || name.eq_ignore_ascii_case(b"h4")
    {
        set_block_kind(doc, st, is_close, BlockKind::Heading2, style);
    } else if name.eq_ignore_ascii_case(b"blockquote") {
        set_block_kind(doc, st, is_close, BlockKind::Quote, style);
    } else if name.eq_ignore_ascii_case(b"p")
        || name.eq_ignore_ascii_case(b"div")
        || name.eq_ignore_ascii_case(b"section")
        || name.eq_ignore_ascii_case(b"article")
        || name.eq_ignore_ascii_case(b"dt")
        || name.eq_ignore_ascii_case(b"dd")
    {
        let orphan_bullet = st.is_orphan_bullet();
        if orphan_bullet {
            st.clear_line_buf();
        } else {
            st.flush(doc);
        }
        st.cur_link = None;
        st.cur_style = style;
        if !is_close && !orphan_bullet && doc.line_count > 0 && !doc.last_line_is_blank() {
            doc.push_line_styled(BlockKind::Paragraph, b"", None, None, None, InlineStyle::default());
        }
        st.cur_kind = BlockKind::Paragraph;
        st.last_was_space = true;
    } else if name.eq_ignore_ascii_case(b"ol") {
        st.flush(doc);
        st.ol_counter = if is_close { None } else { Some(1) };
    } else if name.eq_ignore_ascii_case(b"ul") {
        st.flush(doc);
        st.ol_counter = None;
    } else if name.eq_ignore_ascii_case(b"li") {
        st.flush(doc);
        st.cur_link = None;
        st.cur_style = style;
        if !is_close {
            st.cur_kind = BlockKind::ListItem;
            if let Some(num) = st.ol_counter {
                push_ol_prefix(st, num);
                st.ol_counter = Some(num.saturating_add(1));
            } else {
                st.push_ascii_prefix(b"- ");
            }
        } else {
            st.cur_kind = BlockKind::Paragraph;
        }
        st.last_was_space = true;
    } else if name.eq_ignore_ascii_case(b"tr") {
        st.table_cell_count = 0;
        set_block_kind(doc, st, is_close, BlockKind::TableRow, style);
    } else if !is_close && (name.eq_ignore_ascii_case(b"td") || name.eq_ignore_ascii_case(b"th")) {
        if st.table_cell_count > 0 && st.cur_len > 0 && st.cur_len + 3 <= st.cur.len() {
            st.push_ascii_prefix(b" | ");
        }
        st.table_cell_count = st.table_cell_count.saturating_add(1);
        st.last_was_space = true;
    } else if name.eq_ignore_ascii_case(b"pre") || name.eq_ignore_ascii_case(b"code") {
        set_block_kind(doc, st, is_close, BlockKind::Code, style);
    } else if name.eq_ignore_ascii_case(b"form") {
        handle_form(doc, st, is_close, tag_trim);
    } else if !is_close && name.eq_ignore_ascii_case(b"input") {
        handle_input(doc, st, tag_trim);
    } else if !is_close && name.eq_ignore_ascii_case(b"button") {
        handle_button(doc, st, tag_trim);
    } else if name.eq_ignore_ascii_case(b"a") {
        handle_anchor(doc, st, is_close, tag_trim);
        st.last_was_space = true;
    }
}

#[inline]
fn set_block_kind<const ML: usize, const MK: usize>(
    doc: &mut HtmlDocument<ML, MK>,
    st: &mut ParseState,
    is_close: bool,
    open_kind: BlockKind,
    style: InlineStyle,
) {
    st.flush(doc);
    st.cur_link = None;
    st.cur_style = style;
    st.cur_kind = if is_close { BlockKind::Paragraph } else { open_kind };
    st.last_was_space = true;
}
