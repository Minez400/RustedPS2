//! Zero-allocation `#![no_std]` HTML5 document model, forms, inline images, and layout API.

use crate::css_lite::{InlineStyle, TextAlign};
use crate::html_forms::{
    build_form_submission, FormMethod, HtmlForm, HtmlInput, MAX_HTML_FORMS, MAX_HTML_INPUTS,
};
use crate::html_parse::parse_html_into;
use crate::html_util::{copy_attr_decoded, format_image_placeholder};

/// Maximum inline `<img>` elements tracked per [`HtmlDocument`].
pub const MAX_HTML_IMAGES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Heading1,
    Heading2,
    Paragraph,
    ListItem,
    Link,
    Code,
    Rule,
    Image,
    Quote,
    TableRow,
    InputField,
    SubmitButton,
}

#[derive(Clone, Copy)]
pub struct HtmlLine {
    pub kind: BlockKind,
    pub text: [u8; 96],
    pub text_len: u8,
    pub link_idx: Option<u16>,
    pub image_idx: Option<u8>,
    pub input_idx: Option<u8>,
    pub fg: Option<[u8; 3]>,
    pub bg: Option<[u8; 3]>,
    pub align: TextAlign,
}

impl HtmlLine {
    pub const EMPTY: Self = Self {
        kind: BlockKind::Paragraph,
        text: [0; 96],
        text_len: 0,
        link_idx: None,
        image_idx: None,
        input_idx: None,
        fg: None,
        bg: None,
        align: TextAlign::Left,
    };

    #[inline]
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.text[..self.text_len as usize]).unwrap_or("")
    }
}

#[derive(Clone, Copy)]
pub struct HtmlLink {
    pub href: [u8; 160],
    pub href_len: u8,
    pub label: [u8; 64],
    pub label_len: u8,
    pub line_idx: u16,
}

impl HtmlLink {
    pub const EMPTY: Self = Self {
        href: [0; 160],
        href_len: 0,
        label: [0; 64],
        label_len: 0,
        line_idx: 0,
    };

    #[inline]
    pub fn href_str(&self) -> &str {
        core::str::from_utf8(&self.href[..self.href_len as usize]).unwrap_or("")
    }

    #[inline]
    pub fn label_str(&self) -> &str {
        core::str::from_utf8(&self.label[..self.label_len as usize]).unwrap_or("")
    }
}

#[derive(Clone, Copy)]
pub struct HtmlImage {
    pub src: [u8; 160],
    pub src_len: u8,
    pub alt: [u8; 64],
    pub alt_len: u8,
    pub line_idx: u16,
    pub row_span: u8,
    pub link_idx: Option<u16>,
}

impl HtmlImage {
    pub const EMPTY: Self = Self {
        src: [0; 160],
        src_len: 0,
        alt: [0; 64],
        alt_len: 0,
        line_idx: 0,
        row_span: 1,
        link_idx: None,
    };

    #[inline]
    pub fn src_str(&self) -> &str {
        core::str::from_utf8(&self.src[..self.src_len as usize]).unwrap_or("")
    }

    #[inline]
    pub fn alt_str(&self) -> &str {
        core::str::from_utf8(&self.alt[..self.alt_len as usize]).unwrap_or("")
    }
}

/// Fixed-capacity laid-out HTML5 document ready for GS rendering, images, forms, and link navigation.
pub struct HtmlDocument<const MAX_LINES: usize, const MAX_LINKS: usize> {
    pub title: [u8; 64],
    pub title_len: u8,
    pub base_href: [u8; 160],
    pub base_href_len: u8,
    pub meta_refresh_url: [u8; 160],
    pub meta_refresh_url_len: u8,
    pub lines: [HtmlLine; MAX_LINES],
    pub line_count: usize,
    pub links: [HtmlLink; MAX_LINKS],
    pub link_count: usize,
    pub images: [HtmlImage; MAX_HTML_IMAGES],
    pub image_count: usize,
    pub forms: [HtmlForm; MAX_HTML_FORMS],
    pub form_count: usize,
    pub inputs: [HtmlInput; MAX_HTML_INPUTS],
    pub input_count: usize,
}

impl<const MAX_LINES: usize, const MAX_LINKS: usize> HtmlDocument<MAX_LINES, MAX_LINKS> {
    pub const fn new() -> Self {
        Self {
            title: [0; 64],
            title_len: 0,
            base_href: [0; 160],
            base_href_len: 0,
            meta_refresh_url: [0; 160],
            meta_refresh_url_len: 0,
            lines: [HtmlLine::EMPTY; MAX_LINES],
            line_count: 0,
            links: [HtmlLink::EMPTY; MAX_LINKS],
            link_count: 0,
            images: [HtmlImage::EMPTY; MAX_HTML_IMAGES],
            image_count: 0,
            forms: [HtmlForm::EMPTY; MAX_HTML_FORMS],
            form_count: 0,
            inputs: [HtmlInput::EMPTY; MAX_HTML_INPUTS],
            input_count: 0,
        }
    }

    /// Safe in-place initialization directly into a `MaybeUninit<Self>` slot (keeps ~59 KB off EE stack).
    pub fn init_in_place_slot(dst: &mut core::mem::MaybeUninit<Self>) -> &mut Self {
        // Safety: `init_in_place` initializes every field of `HtmlDocument`.
        unsafe {
            Self::init_in_place(dst.as_mut_ptr());
            dst.assume_init_mut()
        }
    }

    /// Initializes `HtmlDocument` directly in-place at `dst` without a stack temporary.
    ///
    /// # Safety
    /// `dst` must be valid, properly aligned, and writable for `size_of::<Self>()` bytes.
    pub unsafe fn init_in_place(dst: *mut Self) {
        unsafe {
            core::ptr::addr_of_mut!((*dst).title).cast::<u8>().write_bytes(0, 64);
            core::ptr::addr_of_mut!((*dst).title_len).write(0);
            core::ptr::addr_of_mut!((*dst).base_href).cast::<u8>().write_bytes(0, 160);
            core::ptr::addr_of_mut!((*dst).base_href_len).write(0);
            core::ptr::addr_of_mut!((*dst).meta_refresh_url).cast::<u8>().write_bytes(0, 160);
            core::ptr::addr_of_mut!((*dst).meta_refresh_url_len).write(0);
            let mut i = 0;
            while i < MAX_LINES {
                core::ptr::addr_of_mut!((*dst).lines[i]).write(HtmlLine::EMPTY);
                i += 1;
            }
            core::ptr::addr_of_mut!((*dst).line_count).write(0);
            let mut i = 0;
            while i < MAX_LINKS {
                core::ptr::addr_of_mut!((*dst).links[i]).write(HtmlLink::EMPTY);
                i += 1;
            }
            core::ptr::addr_of_mut!((*dst).link_count).write(0);
            let mut i = 0;
            while i < MAX_HTML_IMAGES {
                core::ptr::addr_of_mut!((*dst).images[i]).write(HtmlImage::EMPTY);
                i += 1;
            }
            core::ptr::addr_of_mut!((*dst).image_count).write(0);
            let mut i = 0;
            while i < MAX_HTML_FORMS {
                core::ptr::addr_of_mut!((*dst).forms[i]).write(HtmlForm::EMPTY);
                i += 1;
            }
            core::ptr::addr_of_mut!((*dst).form_count).write(0);
            let mut i = 0;
            while i < MAX_HTML_INPUTS {
                core::ptr::addr_of_mut!((*dst).inputs[i]).write(HtmlInput::EMPTY);
                i += 1;
            }
            core::ptr::addr_of_mut!((*dst).input_count).write(0);
        }
    }

    pub fn clear(&mut self) {
        self.title_len = 0;
        self.base_href_len = 0;
        self.meta_refresh_url_len = 0;
        self.line_count = 0;
        self.link_count = 0;
        self.image_count = 0;
        self.form_count = 0;
        self.input_count = 0;
    }

    #[inline]
    pub fn title_str(&self) -> &str {
        core::str::from_utf8(&self.title[..self.title_len as usize]).unwrap_or("")
    }

    #[inline]
    pub fn base_href_str(&self) -> &str {
        core::str::from_utf8(&self.base_href[..self.base_href_len as usize]).unwrap_or("")
    }

    #[inline]
    pub fn meta_refresh_str(&self) -> &str {
        core::str::from_utf8(&self.meta_refresh_url[..self.meta_refresh_url_len as usize])
            .unwrap_or("")
    }

    /// Initializes a document showing a single standalone image.
    pub fn init_single_image(&mut self, title: &str, src: &str, alt: &str) {
        self.clear();
        self.title_len = copy_attr_decoded(title.as_bytes(), &mut self.title) as u8;
        let mut img = HtmlImage::EMPTY;
        img.src_len = copy_attr_decoded(src.as_bytes(), &mut img.src) as u8;
        img.alt_len = copy_attr_decoded(alt.as_bytes(), &mut img.alt) as u8;
        img.line_idx = 0;
        img.row_span = 1;
        self.images[0] = img;
        self.image_count = 1;

        let mut lbl = [0u8; 96];
        let ln = format_image_placeholder(
            &img.alt[..img.alt_len as usize],
            &img.src[..img.src_len as usize],
            &mut lbl,
        );
        self.push_line_styled(BlockKind::Image, &lbl[..ln], None, Some(0), None, InlineStyle::default());
    }

    /// Expands the vertical row span of `images[img_idx]` to `new_rows`, shifting subsequent lines,
    /// links, images, and form inputs downward so hit-testing stays synchronized.
    pub fn set_image_row_span(&mut self, img_idx: usize, new_rows: u8) -> bool {
        if img_idx >= self.image_count || new_rows == 0 {
            return false;
        }
        let old_rows = usize::from(self.images[img_idx].row_span.max(1));
        let target = usize::from(new_rows);
        if target <= old_rows {
            return true;
        }
        let avail = MAX_LINES.saturating_sub(self.line_count);
        let delta = (target - old_rows).min(avail);
        if delta == 0 {
            return false;
        }

        let img_start = usize::from(self.images[img_idx].line_idx);
        let insert_at = (img_start + old_rows).min(self.line_count);

        let mut k = self.line_count;
        while k > insert_at {
            k -= 1;
            self.lines[k + delta] = self.lines[k];
        }

        let mut cont = HtmlLine::EMPTY;
        cont.kind = BlockKind::Image;
        cont.image_idx = Some(img_idx as u8);
        cont.link_idx = self.images[img_idx].link_idx;
        for slot in &mut self.lines[insert_at..insert_at + delta] {
            *slot = cont;
        }

        self.line_count += delta;
        self.images[img_idx].row_span = (old_rows + delta) as u8;

        for lk in &mut self.links[..self.link_count] {
            if usize::from(lk.line_idx) >= insert_at {
                lk.line_idx = lk.line_idx.saturating_add(delta as u16);
            }
        }
        for (idx, im) in self.images[..self.image_count].iter_mut().enumerate() {
            if idx != img_idx && usize::from(im.line_idx) >= insert_at {
                im.line_idx = im.line_idx.saturating_add(delta as u16);
            }
        }
        for inp in &mut self.inputs[..self.input_count] {
            if usize::from(inp.line_idx) >= insert_at {
                inp.line_idx = inp.line_idx.saturating_add(delta as u16);
            }
        }
        true
    }

    /// Builds a GET URL or POST `(url, body)` submission for `forms[form_idx]`.
    pub fn build_form_submission(
        &self,
        form_idx: usize,
        base_url: &str,
        out_url: &mut [u8],
        out_body: &mut [u8],
    ) -> Option<(FormMethod, usize, usize)> {
        if form_idx >= self.form_count {
            return None;
        }
        let effective_base = if self.base_href_len > 0 {
            self.base_href_str()
        } else {
            base_url
        };
        build_form_submission(
            &self.forms[form_idx],
            &self.inputs[..self.input_count],
            form_idx,
            effective_base,
            out_url,
            out_body,
        )
    }

    pub(crate) fn push_line_styled(
        &mut self,
        kind: BlockKind,
        text: &[u8],
        link_idx: Option<u16>,
        image_idx: Option<u8>,
        input_idx: Option<u8>,
        style: InlineStyle,
    ) {
        if self.line_count >= MAX_LINES {
            return;
        }
        let mut line = HtmlLine::EMPTY;
        line.kind = kind;
        line.link_idx = link_idx;
        line.image_idx = image_idx;
        line.input_idx = input_idx;
        line.fg = style.fg;
        line.bg = style.bg;
        line.align = style.align;
        let mut n = text.len().min(line.text.len());
        while n > 0 && n < text.len() && (text[n] & 0xC0) == 0x80 {
            n -= 1;
        }
        line.text[..n].copy_from_slice(&text[..n]);
        line.text_len = n as u8;
        self.lines[self.line_count] = line;
        self.line_count += 1;
    }

    pub(crate) fn last_line_is_blank(&self) -> bool {
        self.line_count > 0
            && self.lines[self.line_count - 1].kind == BlockKind::Paragraph
            && self.lines[self.line_count - 1].text_len == 0
    }

    /// Parses plain text or JSON into wrapped `Code`/`Paragraph` lines.
    pub fn parse_plain_text(&mut self, src: &[u8], max_cols: usize) {
        self.clear();
        let cols = max_cols.clamp(24, 94);
        for raw_line in src.split(|&b| b == b'\n') {
            let trimmed = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
            if trimmed.is_empty() {
                self.push_line_styled(BlockKind::Paragraph, b"", None, None, None, InlineStyle::default());
                continue;
            }
            let mut pos = 0usize;
            while pos < trimmed.len() && self.line_count < MAX_LINES {
                let end = (pos + cols).min(trimmed.len());
                let mut clean = [0u8; 96];
                let mut n = 0usize;
                for &b in &trimmed[pos..end] {
                    clean[n] = if (0x20..=0x7E).contains(&b) { b } else { b' ' };
                    n += 1;
                }
                self.push_line_styled(BlockKind::Code, &clean[..n], None, None, None, InlineStyle::default());
                pos = end;
            }
        }
    }

    /// Parses an HTML document into styled lines, images, forms, and navigable links wrapped to `max_cols`.
    pub fn parse_html(&mut self, html: &[u8], max_cols: usize) {
        self.parse_html_with_options(html, max_cols, false);
    }

    /// Parses an HTML document with optional Reader Mode (extracts `<article>`/`<main>` and skips nav/chrome).
    pub fn parse_html_with_options(&mut self, html: &[u8], max_cols: usize, reader_mode: bool) {
        parse_html_into(self, html, max_cols, reader_mode);
    }
}

impl<const MAX_LINES: usize, const MAX_LINKS: usize> Default
    for HtmlDocument<MAX_LINES, MAX_LINKS>
{
    fn default() -> Self {
        Self::new()
    }
}
