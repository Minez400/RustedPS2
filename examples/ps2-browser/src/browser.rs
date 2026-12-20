//! Multi-tab PS2 browser state: tabs, history, non-blocking DEV9/DHCP bootstrap,
//! interactive HTML forms, Reader Mode, and OSK input.

use ps2::net::resolve_relative_url;
use ps2::prelude::FontHandle;
use ps2::raw::engine::html_forms::{FormMethod, InputKind};

use crate::browser_errors::{copy_utf8_prefix, normalize_user_input};
use crate::config::BrowserConfig;
use crate::images::ImagePool;
use crate::video_stream::VideoStreamPlayer;

pub use crate::tab::{
    NetState, OverlayMode, TabState, MAX_TABS, OSK_COLS, OSK_KEYS, OSK_KEYS_SHIFT, OSK_ROWS,
};

pub struct BrowserState {
    pub tabs: [TabState; MAX_TABS],
    pub tab_order: [u8; MAX_TABS],
    pub tab_count: usize,
    pub active_tab: usize,
    pub images: ImagePool,
    pub video: VideoStreamPlayer,
    pub net_buf: [u8; 1_048_576],
    pub net_state: NetState,
    pub net_poll_ticks: u32,
    pub light_page_theme: bool,
    pub reader_mode: bool,
    pub load_images: bool,
    pub proxy_url: [u8; 160],
    pub proxy_url_len: usize,
    pub doc_font: FontHandle,
    pub overlay: OverlayMode,
    pub menu_cursor: usize,
    pub bookmark_cursor: usize,
    pub speed_dial_cursor: usize,
    pub cursor_x: f32,
    pub cursor_y: f32,
    pub osk_row: usize,
    pub osk_col: usize,
    pub osk_shift: bool,
    pub osk_shortcut_idx: Option<usize>,
    pub osk_buf: [u8; 192],
    pub osk_len: usize,
    pub editing_input: Option<usize>,
    pub pending_url: [u8; 192],
    pub pending_len: usize,
    pub pending_post_body: [u8; 512],
    pub pending_post_len: usize,
    pub pending_is_post: bool,
    pub pending_push_hist: bool,
    pub loading_anim: u32,
}

impl BrowserState {
    pub const fn new() -> Self {
        Self {
            tabs: [TabState::new(), TabState::new(), TabState::new(), TabState::new()],
            tab_order: [0, 1, 2, 3],
            tab_count: 1,
            active_tab: 0,
            images: ImagePool::new(),
            video: VideoStreamPlayer::new(),
            net_buf: [0; 1_048_576],
            net_state: NetState::Idle,
            net_poll_ticks: 0,
            light_page_theme: true,
            reader_mode: false,
            load_images: true,
            proxy_url: [0; 160],
            proxy_url_len: 0,
            doc_font: FontHandle::DEFAULT,
            overlay: OverlayMode::None,
            menu_cursor: 0,
            bookmark_cursor: 0,
            speed_dial_cursor: 0,
            cursor_x: 320.0,
            cursor_y: 220.0,
            osk_row: 1,
            osk_col: 0,
            osk_shift: false,
            osk_shortcut_idx: None,
            osk_buf: [0; 192],
            osk_len: 0,
            editing_input: None,
            pending_url: [0; 192],
            pending_len: 0,
            pending_post_body: [0; 512],
            pending_post_len: 0,
            pending_is_post: false,
            pending_push_hist: false,
            loading_anim: 0,
        }
    }

    #[inline]
    pub fn active_slot(&self) -> usize {
        self.tab_order[self.active_tab] as usize
    }

    #[inline]
    pub fn tab_at(&self, visible_idx: usize) -> &TabState {
        let slot = self.tab_order[visible_idx.min(MAX_TABS - 1)] as usize;
        &self.tabs[slot]
    }

    #[inline]
    pub fn active(&self) -> &TabState {
        &self.tabs[self.active_slot()]
    }

    #[inline]
    pub fn active_mut(&mut self) -> &mut TabState {
        let slot = self.active_slot();
        &mut self.tabs[slot]
    }

    pub fn osk_str(&self) -> &str {
        core::str::from_utf8(&self.osk_buf[..self.osk_len]).unwrap_or("")
    }

    pub fn is_loading(&self) -> bool {
        self.pending_len > 0
    }

    pub fn proxy_url_str(&self) -> &str {
        core::str::from_utf8(&self.proxy_url[..self.proxy_url_len]).unwrap_or("")
    }

    pub fn apply_config(&mut self, cfg: &BrowserConfig) {
        self.light_page_theme = cfg.light_theme;
        self.reader_mode = cfg.reader_mode;
        self.load_images = cfg.load_images;
        self.proxy_url_len = copy_utf8_prefix(cfg.proxy_url_str(), &mut self.proxy_url);
    }

    pub fn save_current_config(&self) {
        let mut cfg = BrowserConfig::defaults();
        cfg.light_theme = self.light_page_theme;
        cfg.reader_mode = self.reader_mode;
        cfg.load_images = self.load_images;
        cfg.set_proxy_url(self.proxy_url_str());
        cfg.save_to_disk();
    }

    pub fn start_network_background(&mut self) {
        let bundle = ps2::embed_native_net_irx!("irx");
        match ps2::net::start_with_bundle(&bundle) {
            Ok(cfg) => {
                self.net_state = if cfg.is_ready() {
                    NetState::Online(cfg.ip)
                } else {
                    NetState::DhcpPending
                };
            }
            Err(_) => {
                self.net_state = NetState::Unavailable;
            }
        }
    }

    pub fn poll_network_background(&mut self) {
        if !matches!(self.net_state, NetState::DhcpPending) {
            return;
        }
        self.net_poll_ticks = self.net_poll_ticks.wrapping_add(1);
        if !self.net_poll_ticks.is_multiple_of(20) {
            return;
        }
        if let Some(cfg) = ps2::net::ip_config() {
            if cfg.is_ready() {
                self.net_state = NetState::Online(cfg.ip);
            }
        }
    }

    pub fn switch_tab(&mut self, idx: usize) {
        if idx < self.tab_count && idx != self.active_tab {
            self.active_tab = idx;
            self.sync_active_tab_images();
        }
    }

    pub fn new_tab(&mut self, max_cols: usize) {
        if self.tab_count >= MAX_TABS {
            return;
        }
        let vis_idx = self.tab_count;
        let slot = self.tab_order[vis_idx] as usize;
        self.tabs[slot].reset();
        self.tab_count += 1;
        self.active_tab = vis_idx;
        self.navigate_immediate("about:home", true, max_cols);
    }

    pub fn close_tab(&mut self, idx: usize) {
        if self.tab_count <= 1 || idx >= self.tab_count {
            return;
        }
        let freed_slot = self.tab_order[idx];
        self.images.release_if_owner(freed_slot as usize);
        for i in idx + 1..self.tab_count {
            self.tab_order[i - 1] = self.tab_order[i];
        }
        self.tab_order[self.tab_count - 1] = freed_slot;
        self.tab_count -= 1;
        if self.active_tab >= self.tab_count {
            self.active_tab = self.tab_count - 1;
        }
        self.sync_active_tab_images();
    }

    pub fn open_url_osk(&mut self) {
        self.editing_input = None;
        let slot = self.active_slot();
        if self.tabs[slot].is_home_speed_dial() {
            self.osk_len = 0;
        } else {
            let n = self.tabs[slot].url_len;
            self.osk_buf[..n].copy_from_slice(&self.tabs[slot].url[..n]);
            self.osk_len = n;
        }
        self.reset_osk_cursor();
    }

    pub fn open_form_input(&mut self, input_idx: usize) {
        let slot = self.active_slot();
        if input_idx >= self.tabs[slot].doc.input_count {
            return;
        }
        if self.tabs[slot].doc.inputs[input_idx].kind == InputKind::Checkbox {
            let inp = &mut self.tabs[slot].doc.inputs[input_idx];
            inp.checked = !inp.checked;
            let line_idx = inp.line_idx as usize;
            let lbl: &[u8] = if inp.checked { b"[x] Opcao" } else { b"[ ] Opcao" };
            if line_idx < self.tabs[slot].doc.line_count {
                self.tabs[slot].doc.lines[line_idx].text[..lbl.len()].copy_from_slice(lbl);
                self.tabs[slot].doc.lines[line_idx].text_len = lbl.len() as u8;
            }
            return;
        }
        if !self.tabs[slot].doc.inputs[input_idx].is_editable_text() {
            return;
        }
        let n = self.tabs[slot].doc.inputs[input_idx].value_len as usize;
        self.osk_buf[..n].copy_from_slice(&self.tabs[slot].doc.inputs[input_idx].value[..n]);
        self.osk_len = n;
        self.editing_input = Some(input_idx);
        self.reset_osk_cursor();
    }

    fn reset_osk_cursor(&mut self) {
        self.osk_row = 1;
        self.osk_col = 0;
        self.osk_shift = false;
        self.osk_shortcut_idx = None;
        self.overlay = OverlayMode::Osk;
    }

    pub fn submit_form(&mut self, form_idx: usize, max_cols: usize) {
        let mut base_copy = [0u8; 192];
        let blen = self.active().url_len;
        base_copy[..blen].copy_from_slice(&self.active().url[..blen]);
        let base_url = core::str::from_utf8(&base_copy[..blen]).unwrap_or("");

        let mut out_url = [0u8; 192];
        let mut out_body = [0u8; 512];
        let Some((method, ulen, body_len)) =
            self.active().doc.build_form_submission(form_idx, base_url, &mut out_url, &mut out_body)
        else {
            self.active_mut().set_status("Nao foi possivel montar formulario");
            return;
        };
        let Ok(url_s) = core::str::from_utf8(&out_url[..ulen]) else {
            return;
        };
        match method {
            FormMethod::Get => self.queue_navigate(url_s, true, max_cols),
            FormMethod::Post => {
                self.pending_len = copy_utf8_prefix(url_s, &mut self.pending_url);
                self.pending_post_body[..body_len].copy_from_slice(&out_body[..body_len]);
                self.pending_post_len = body_len;
                self.pending_is_post = true;
                self.pending_push_hist = true;
                self.loading_anim = 1;
                let t = self.active_mut();
                t.set_url(url_s);
                t.set_status_fmt(format_args!("Enviando POST para {url_s}..."));
            }
        }
    }

    pub fn osk_push_str(&mut self, s: &str) {
        for &b in s.as_bytes() {
            if self.osk_len < self.osk_buf.len() {
                self.osk_buf[self.osk_len] = b;
                self.osk_len += 1;
            }
        }
    }

    pub fn osk_pop_char(&mut self) {
        if self.osk_len == 0 {
            return;
        }
        self.osk_len -= 1;
        while self.osk_len > 0 && (self.osk_buf[self.osk_len] & 0xC0) == 0x80 {
            self.osk_len -= 1;
        }
    }

    pub fn queue_navigate(&mut self, raw_target: &str, push_hist: bool, max_cols: usize) {
        let mut norm_buf = [0u8; 192];
        let target = normalize_user_input(raw_target, &mut norm_buf);
        if target.is_empty() {
            return;
        }
        self.pending_is_post = false;
        self.pending_post_len = 0;
        if target.starts_with("about:") && !target.eq_ignore_ascii_case("about:youtube") {
            self.navigate_immediate(target, push_hist, max_cols);
            return;
        }
        self.pending_len = copy_utf8_prefix(target, &mut self.pending_url);
        self.pending_push_hist = push_hist;
        self.loading_anim = 1;
        let t = self.active_mut();
        t.set_url(target);
        t.set_status_fmt(format_args!("Carregando {target}..."));
    }

    pub fn pump_pending_navigation(&mut self, max_cols: usize) {
        if self.pending_len == 0 {
            return;
        }
        let mut copy = [0u8; 192];
        let n = self.pending_len;
        copy[..n].copy_from_slice(&self.pending_url[..n]);
        let push = self.pending_push_hist;
        let is_post = self.pending_is_post;
        let mut body_copy = [0u8; 512];
        let body_len = self.pending_post_len;
        if is_post {
            body_copy[..body_len].copy_from_slice(&self.pending_post_body[..body_len]);
        }
        self.pending_len = 0;
        self.pending_is_post = false;
        self.pending_post_len = 0;
        if let Ok(u) = core::str::from_utf8(&copy[..n]) {
            if is_post {
                self.navigate_post_immediate(u, &body_copy[..body_len], push, max_cols);
            } else {
                self.navigate_immediate(u, push, max_cols);
            }
        }
    }

    pub fn go_back(&mut self, max_cols: usize) {
        let tab = self.active_mut();
        if tab.history_pos == 0 {
            return;
        }
        tab.history_pos -= 1;
        let mut copy = [0u8; 192];
        let n = tab.history_lens[tab.history_pos] as usize;
        copy[..n].copy_from_slice(&tab.history[tab.history_pos][..n]);
        if let Ok(u) = core::str::from_utf8(&copy[..n]) {
            self.queue_navigate(u, false, max_cols);
        }
    }

    pub fn go_forward(&mut self, max_cols: usize) {
        let tab = self.active_mut();
        if tab.history_pos + 1 >= tab.history_count {
            return;
        }
        tab.history_pos += 1;
        let mut copy = [0u8; 192];
        let n = tab.history_lens[tab.history_pos] as usize;
        copy[..n].copy_from_slice(&tab.history[tab.history_pos][..n]);
        if let Ok(u) = core::str::from_utf8(&copy[..n]) {
            self.queue_navigate(u, false, max_cols);
        }
    }

    pub fn reload_current(&mut self, max_cols: usize) {
        let mut copy = [0u8; 192];
        let n = self.active().url_len;
        copy[..n].copy_from_slice(&self.active().url[..n]);
        if let Ok(u) = core::str::from_utf8(&copy[..n]) {
            self.queue_navigate(u, false, max_cols);
        }
    }

    pub fn open_link_index(&mut self, link_idx: usize, max_cols: usize) {
        let tab = self.active();
        if link_idx >= tab.doc.link_count {
            return;
        }
        let mut href_copy = [0u8; 160];
        let hlen = tab.doc.links[link_idx].href_len as usize;
        href_copy[..hlen].copy_from_slice(&tab.doc.links[link_idx].href[..hlen]);
        let href = core::str::from_utf8(&href_copy[..hlen]).unwrap_or("");

        let mut base_copy = [0u8; 192];
        let blen = if tab.doc.base_href_len > 0 {
            let l = tab.doc.base_href_len as usize;
            base_copy[..l].copy_from_slice(&tab.doc.base_href[..l]);
            l
        } else {
            let l = tab.url_len;
            base_copy[..l].copy_from_slice(&tab.url[..l]);
            l
        };
        let base = core::str::from_utf8(&base_copy[..blen]).unwrap_or("");

        let mut resolved_buf = [0u8; 192];
        if let Some(next_url) = resolve_relative_url(base, href, &mut resolved_buf) {
            self.queue_navigate(next_url, true, max_cols);
        } else if href.trim().starts_with('#') {
            self.active_mut().set_status("Ancora interna (#) na pagina atual");
        } else {
            self.active_mut().set_status("Esquema de link nao suportado (ex: mailto:)");
        }
    }
}
