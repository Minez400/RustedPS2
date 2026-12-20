//! Per-tab state, history stack, network status enum, overlay modes, and OSK keymaps.

use core::fmt::Write;

use ps2::raw::engine::html::HtmlDocument;

use crate::browser_errors::{copy_utf8_prefix, FixedWriter};

pub const MAX_TABS: usize = 4;
pub const OSK_ROWS: usize = 4;
pub const OSK_COLS: usize = 12;
pub const OSK_KEYS: [[u8; OSK_COLS]; OSK_ROWS] = [
    *b"1234567890-/",
    *b"qwertyuiop.:",
    *b"asdfghjkl_?=",
    *b"zxcvbnm &\x08\x0D\x1B",
];
pub const OSK_KEYS_SHIFT: [[u8; OSK_COLS]; OSK_ROWS] = [
    *b"!@#$%^*()+~/",
    *b"QWERTYUIOP,;",
    *b"ASDFGHJKL-?=",
    *b"ZXCVBNM &\x08\x0D\x1B",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetState {
    Idle,
    DhcpPending,
    Online([u8; 4]),
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayMode {
    None,
    Menu,
    Bookmarks,
    Osk,
}

pub struct TabState {
    pub doc: HtmlDocument<1536, 256>,
    pub url: [u8; 192],
    pub url_len: usize,
    pub history: [[u8; 192]; 12],
    pub history_lens: [u8; 12],
    pub history_count: usize,
    pub history_pos: usize,
    pub scroll: usize,
    pub selected_link: usize,
    pub status_code: u16,
    pub status_msg: [u8; 96],
    pub status_len: usize,
    pub truncated: bool,
}

impl TabState {
    pub const fn new() -> Self {
        Self {
            doc: HtmlDocument::new(),
            url: [0; 192],
            url_len: 0,
            history: [[0; 192]; 12],
            history_lens: [0; 12],
            history_count: 0,
            history_pos: 0,
            scroll: 0,
            selected_link: 0,
            status_code: 200,
            status_msg: [0; 96],
            status_len: 0,
            truncated: false,
        }
    }

    pub fn reset(&mut self) {
        self.doc.clear();
        self.url_len = 0;
        self.history_count = 0;
        self.history_pos = 0;
        self.scroll = 0;
        self.selected_link = 0;
        self.status_code = 200;
        self.status_len = 0;
        self.truncated = false;
    }

    pub fn url_str(&self) -> &str {
        core::str::from_utf8(&self.url[..self.url_len]).unwrap_or("")
    }

    pub fn status_str(&self) -> &str {
        core::str::from_utf8(&self.status_msg[..self.status_len]).unwrap_or("")
    }

    pub fn is_home_speed_dial(&self) -> bool {
        self.url_str().eq_ignore_ascii_case("about:home")
    }

    pub fn tab_label(&self) -> &str {
        if self.is_home_speed_dial() {
            return "Inicio";
        }
        if self.doc.title_len > 0 {
            return self.doc.title_str();
        }
        let u = self.url_str();
        if let Some(rest) = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://")) {
            return rest.split('/').next().unwrap_or(rest);
        }
        if let Some(rest) = u.strip_prefix("file://") {
            return rest;
        }
        if u.is_empty() { "Nova Aba" } else { u }
    }

    pub fn set_status(&mut self, msg: &str) {
        self.status_len = copy_utf8_prefix(msg, &mut self.status_msg);
    }

    pub(crate) fn set_url(&mut self, u: &str) {
        self.url_len = copy_utf8_prefix(u, &mut self.url);
    }

    pub(crate) fn push_history(&mut self, u: &str) {
        if self.history_count > 0 && self.history_pos + 1 < self.history_count {
            self.history_count = self.history_pos + 1;
        }
        if self.history_count >= self.history.len() {
            for i in 1..self.history.len() {
                self.history[i - 1] = self.history[i];
                self.history_lens[i - 1] = self.history_lens[i];
            }
            self.history_count = self.history.len() - 1;
        }
        let idx = self.history_count;
        let n = copy_utf8_prefix(u, &mut self.history[idx]);
        self.history_lens[idx] = n as u8;
        self.history_pos = idx;
        self.history_count += 1;
    }

    pub(crate) fn set_status_fmt(&mut self, args: core::fmt::Arguments<'_>) {
        self.status_len = 0;
        let _ = Write::write_fmt(
            &mut FixedWriter(&mut self.status_msg, &mut self.status_len),
            args,
        );
    }
}
