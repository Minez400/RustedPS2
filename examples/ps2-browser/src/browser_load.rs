//! HTTP/1.1 GET/POST, local `file://`, progressive image queue, and direct image loading.

use ps2::net::{resolve_relative_url, Http, HttpError, NetError};
use ps2::raw::engine::image_decode::looks_like_image_bytes;

use crate::browser::{BrowserState, NetState};
use crate::browser_errors::{build_proxied_url, copy_utf8_prefix};
use crate::images::{pump_next_page_image, rows_for_image_height, ImageStatus};
use crate::pages::{ABOUT_HELP_HTML, ABOUT_NETWORK_HTML};
use crate::video_stream::{resolve_youtube_portal_url, resolve_youtube_stream_url};

impl BrowserState {
    pub fn navigate_immediate(&mut self, target: &str, push_hist: bool, max_cols: usize) {
        self.navigate_inner(target, None, push_hist, max_cols);
    }

    pub fn navigate_post_immediate(
        &mut self,
        target: &str,
        body: &[u8],
        push_hist: bool,
        max_cols: usize,
    ) {
        self.navigate_inner(target, Some(body), push_hist, max_cols);
    }

    fn navigate_inner(
        &mut self,
        target: &str,
        post_body: Option<&[u8]>,
        push_hist: bool,
        max_cols: usize,
    ) {
        let trimmed = target.trim();
        if trimmed.is_empty() {
            return;
        }
        let slot = self.active_slot();
        {
            let tab = &mut self.tabs[slot];
            tab.set_url(trimmed);
            if push_hist {
                tab.push_history(trimmed);
            }
            tab.scroll = 0;
            tab.selected_link = 0;
            tab.truncated = false;
        }

        if trimmed.eq_ignore_ascii_case("about:home") {
            self.images.release_if_owner(slot);
            let tab = &mut self.tabs[slot];
            tab.status_code = 200;
            tab.doc.clear();
            tab.set_status("Speed Dial pronto - aponte com o Analogico ou D-Pad e aperte [X].");
            return;
        }
        if trimmed.eq_ignore_ascii_case("about:help") {
            self.images.release_if_owner(slot);
            let tab = &mut self.tabs[slot];
            tab.status_code = 200;
            tab.doc.parse_html(ABOUT_HELP_HTML, max_cols);
            tab.set_status("Guia de controles no estilo console (PS3).");
            return;
        }
        if trimmed.eq_ignore_ascii_case("about:network") {
            self.images.release_if_owner(slot);
            let tab = &mut self.tabs[slot];
            tab.status_code = 200;
            tab.doc.parse_html(ABOUT_NETWORK_HTML, max_cols);
            tab.set_status("Guia de configuracao de rede PCSX2 / DEV9.");
            return;
        }
        if let Some(local_path) = trimmed.strip_prefix("file://") {
            self.load_local_file(local_path, trimmed, max_cols);
            return;
        }

        let mut pcopy = [0u8; 160];
        let plen = self.proxy_url_len;
        pcopy[..plen].copy_from_slice(&self.proxy_url[..plen]);
        let proxy_s = core::str::from_utf8(&pcopy[..plen]).unwrap_or("");

        // Route `about:youtube` or bare `youtube.com` to `<proxy>/yt` automatically.
        let mut yt_portal_buf = [0u8; 256];
        if let Some(portal_url) = resolve_youtube_portal_url(trimmed, proxy_s, &mut yt_portal_buf) {
            self.tabs[slot].set_url(portal_url);
            self.load_http_url(portal_url, None, max_cols);
            return;
        }

        // Launch native Cinema Video Player for `/yt-stream?v=...`, `youtube.com/watch?v=...`, or `youtu.be/...`.
        let mut yt_stream_buf = [0u8; 256];
        if let Some(stream_url) = resolve_youtube_stream_url(trimmed, proxy_s, &mut yt_stream_buf) {
            self.launch_video_stream(stream_url, trimmed, max_cols);
            return;
        }

        self.load_http_url(trimmed, post_body, max_cols);
    }

    fn ensure_network_ready(&mut self) {
        if matches!(self.net_state, NetState::Idle | NetState::Unavailable) {
            self.start_network_background();
        }
        if matches!(self.net_state, NetState::DhcpPending) {
            if let Ok(cfg) = ps2::net::wait_dhcp(3800) {
                if cfg.is_ready() {
                    self.net_state = NetState::Online(cfg.ip);
                }
            }
        }
    }

    fn launch_video_stream(&mut self, stream_url: &str, display_title: &str, max_cols: usize) {
        self.ensure_network_ready();
        let Ok(tex) = self.images.borrow_video_slot() else {
            self.render_error_page(
                500,
                "Sem Slot VRAM",
                "Nao foi possivel alocar textura de video.",
                max_cols,
            );
            return;
        };
        if self.video.start(stream_url, display_title, tex).is_err() {
            let mut err_copy = [0u8; 160];
            let elen = self.video.error_len;
            err_copy[..elen].copy_from_slice(&self.video.error_msg[..elen]);
            let msg = core::str::from_utf8(&err_copy[..elen]).unwrap_or("Erro ao abrir video");
            self.render_error_page(503, "Video YouTube Indisponivel", msg, max_cols);
        }
    }

    /// Re-queues VRAM image slots when switching back to a tab whose images were evicted.
    pub fn sync_active_tab_images(&mut self) {
        let slot = self.active_slot();
        let img_count = self.tabs[slot].doc.image_count;
        if img_count == 0 || self.images.owner_tab_slot == Some(slot) {
            return;
        }
        self.images.begin_tab_load(slot, img_count);
    }

    /// Streams at most 1 inline image per frame so scrolling/UI stay silky smooth at 60 FPS.
    pub fn pump_next_image(&mut self) {
        if !self.load_images {
            return;
        }
        let slot = self.active_slot();
        let online = matches!(self.net_state, NetState::Online(_));
        let mut proxy_copy = [0u8; 160];
        let plen = self.proxy_url_len;
        proxy_copy[..plen].copy_from_slice(&self.proxy_url[..plen]);
        let proxy_s = core::str::from_utf8(&proxy_copy[..plen]).unwrap_or("");
        pump_next_page_image(
            &mut self.images,
            &mut self.tabs[slot],
            slot,
            &mut self.net_buf,
            online,
            proxy_s,
        );
    }

    fn load_local_file(&mut self, path: &str, full_url: &str, max_cols: usize) {
        #[cfg(target_arch = "mips")]
        {
            use ps2::fs::{OpenFlags, VfsReadSeek};
            let slot = self.active_slot();
            match ps2::fs::Fs::open(path, OpenFlags::RDONLY) {
                Ok(mut f) => {
                    let mut got = 0usize;
                    while got < self.net_buf.len() {
                        match f.read(&mut self.net_buf[got..]) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => got += n,
                        }
                    }
                    let is_html = has_html_ext(path) || looks_like_html(&self.net_buf[..got]);
                    let is_img = !is_html && looks_like_image_bytes(&self.net_buf[..got]);
                    let reader = self.reader_mode;
                    let tab = &mut self.tabs[slot];
                    tab.status_code = 200;
                    if is_img {
                        let name = url_basename(path);
                        tab.doc.init_single_image(name, full_url, name);
                        self.images.begin_tab_load(slot, 1);
                        self.images.next_to_load = 1;
                        match self.images.decode_and_upload(0, &self.net_buf[..got]) {
                            Ok((_, fit_h, orig_w, orig_h)) => {
                                tab.doc.set_image_row_span(0, rows_for_image_height(fit_h));
                                tab.set_status_fmt(format_args!(
                                    "Imagem local ({orig_w}x{orig_h}, {got} B)"
                                ));
                            }
                            Err(reason) => {
                                self.images.entries[0] = ImageStatus::Failed(reason);
                                tab.set_status_fmt(format_args!(
                                    "Falha ao decodificar imagem ({reason})"
                                ));
                            }
                        }
                        return;
                    }
                    if is_html {
                        tab.doc.parse_html_with_options(&self.net_buf[..got], max_cols, reader);
                        if tab.doc.image_count > 0 {
                            self.images.begin_tab_load(slot, tab.doc.image_count);
                        } else {
                            self.images.release_if_owner(slot);
                        }
                        tab.set_status_fmt(format_args!("Local ({got} B)"));
                    } else {
                        self.images.release_if_owner(slot);
                        tab.doc.parse_plain_text(&self.net_buf[..got], max_cols);
                        tab.set_status_fmt(format_args!("Arquivo local ({got} B)"));
                    }
                }
                Err(_) => {
                    self.images.release_if_owner(slot);
                    self.render_error_page(
                        404,
                        "Arquivo Local Nao Encontrado",
                        "Verifique se o caminho existe em host:, mass: ou mc0:.",
                        max_cols,
                    );
                }
            }
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (path, full_url);
            self.render_error_page(
                404,
                "Modo Host",
                "Leitura local disponivel no PlayStation 2 / PCSX2.",
                max_cols,
            );
        }
    }

    fn load_http_url(&mut self, url: &str, post_body: Option<&[u8]>, max_cols: usize) {
        self.ensure_network_ready();
        let slot = self.active_slot();
        if matches!(self.net_state, NetState::Unavailable) {
            self.images.release_if_owner(slot);
            self.render_error_page(
                0,
                "Adaptador DEV9 Ethernet Inativo",
                "Os drivers IOP foram embutidos, mas DEV9/SMAP nao respondeu. Ative Ethernet -> Sockets em Configuracoes -> Rede e HDD (DEV9) no PCSX2.",
                max_cols,
            );
            return;
        }
        if matches!(self.net_state, NetState::DhcpPending) {
            self.images.release_if_owner(slot);
            self.render_error_page(
                0,
                "Sem Endereco IP (DHCP sem resposta)",
                "A placa Ethernet iniciou, mas o DHCP nao atribuiu IP em 4s. No PCSX2, selecione Ethernet -> Tipo: Sockets (NAT) e clique em Recarregar.",
                max_cols,
            );
            return;
        }

        let mut proxied_buf = [0u8; 384];
        let is_direct_proxy_route = url.contains("/yt")
            || (self.proxy_url_len > 0 && url.starts_with(self.proxy_url_str()));
        let fetch_url = if post_body.is_none() && self.proxy_url_len > 0 && !is_direct_proxy_route {
            let mut pcopy = [0u8; 160];
            let plen = self.proxy_url_len;
            pcopy[..plen].copy_from_slice(&self.proxy_url[..plen]);
            let proxy_base = core::str::from_utf8(&pcopy[..plen]).unwrap_or("");
            build_proxied_url(proxy_base, url, &mut proxied_buf).unwrap_or(url)
        } else {
            url
        };

        let mut using_proxy = fetch_url != url;
        let req_res = match post_body {
            Some(b) => Http::post_truncated(url, b, &mut self.net_buf),
            None => match Http::get_truncated(fetch_url, &mut self.net_buf) {
                Err(HttpError::Network(NetError::ConnectFailed | NetError::Timeout))
                    if using_proxy =>
                {
                    // Optional rps2 proxy is offline: fall back seamlessly to direct PS2 HTTP/TLS.
                    using_proxy = false;
                    Http::get_truncated(url, &mut self.net_buf)
                }
                other => other,
            },
        };
        let reader = self.reader_mode;

        let parsed_kind = match req_res {
            Ok((resp, truncated)) => {
                let code = resp.status;
                let is_https = resp.is_https;
                let bytes_len = resp.body.len();
                let is_img = is_image_content_type(resp.content_type)
                    || (!looks_like_html(resp.body) && looks_like_image_bytes(resp.body));
                let is_html = !is_img
                    && (contains_html_ct(resp.content_type) || looks_like_html(resp.body));
                let final_u = if using_proxy { "" } else { resp.final_url_str() };
                let tab = &mut self.tabs[slot];
                if !final_u.is_empty() {
                    tab.set_url(final_u);
                }
                tab.status_code = code;
                tab.truncated = truncated;

                if is_img {
                    let display_url = if final_u.is_empty() { url } else { final_u };
                    let name = url_basename(display_url);
                    tab.doc.init_single_image(name, display_url, name);
                    self.images.begin_tab_load(slot, 1);
                    self.images.next_to_load = 1;
                    if truncated {
                        self.images.entries[0] = ImageStatus::Failed(">1MB");
                        tab.set_status("Imagem maior que 1 MB");
                    } else {
                        match self.images.decode_and_upload(0, resp.body) {
                            Ok((_, fit_h, orig_w, orig_h)) => {
                                tab.doc.set_image_row_span(0, rows_for_image_height(fit_h));
                                let proto = if is_https { "HTTPS" } else { "HTTP" };
                                tab.set_status_fmt(format_args!(
                                    "{proto} {code} IMG {orig_w}x{orig_h} ({bytes_len} B)"
                                ));
                            }
                            Err(reason) => {
                                self.images.entries[0] = ImageStatus::Failed(reason);
                                tab.set_status_fmt(format_args!("Falha imagem ({reason})"));
                            }
                        }
                    }
                    return;
                }

                if is_html {
                    tab.doc.parse_html_with_options(resp.body, max_cols, reader);
                } else {
                    tab.doc.parse_plain_text(resp.body, max_cols);
                }
                Ok((code, is_https, bytes_len, is_html, truncated))
            }
            Err(err) => Err(err),
        };

        match parsed_kind {
            Ok((code, is_https, bytes_len, is_html, truncated)) => {
                self.finish_http_document(slot, url, code, is_https, bytes_len, is_html, truncated, reader, max_cols);
            }
            Err(err) => self.handle_http_error(slot, err, max_cols),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_http_document(
        &mut self,
        slot: usize,
        url: &str,
        code: u16,
        is_https: bool,
        bytes_len: usize,
        is_html: bool,
        truncated: bool,
        reader: bool,
        max_cols: usize,
    ) {
        // Auto-learn proxy base when user opens `http://<PC_IP>:8080/yt` directly.
        if code == 200 && url.contains("/yt") {
            if let Some(idx) = url.find("/yt") {
                let base = &url[..idx];
                if base.starts_with("http://") && base != self.proxy_url_str() {
                    self.proxy_url_len = copy_utf8_prefix(base, &mut self.proxy_url);
                    self.save_current_config();
                }
            }
        }
        // Follow `<meta http-equiv="refresh">` automatically if pointing to a new URL.
        if is_html && self.tabs[slot].doc.meta_refresh_url_len > 0 {
            let mut base_copy = [0u8; 192];
            let bl = self.tabs[slot].url_len;
            base_copy[..bl].copy_from_slice(&self.tabs[slot].url[..bl]);
            let base = core::str::from_utf8(&base_copy[..bl]).unwrap_or("");
            let mut mcopy = [0u8; 160];
            let ml = self.tabs[slot].doc.meta_refresh_url_len as usize;
            mcopy[..ml].copy_from_slice(&self.tabs[slot].doc.meta_refresh_url[..ml]);
            let rel = core::str::from_utf8(&mcopy[..ml]).unwrap_or("");
            let mut refresh_target = [0u8; 192];
            if let Some(next_u) = resolve_relative_url(base, rel, &mut refresh_target) {
                if next_u != base {
                    let rlen = next_u.len();
                    if let Ok(next_str) = core::str::from_utf8(&refresh_target[..rlen]) {
                        self.queue_navigate(next_str, false, max_cols);
                        return;
                    }
                }
            }
        }

        let img_count = self.tabs[slot].doc.image_count;
        if is_html && img_count > 0 && self.load_images {
            self.images.begin_tab_load(slot, img_count);
        } else {
            self.images.release_if_owner(slot);
        }
        let tab = &mut self.tabs[slot];
        let proto = if is_https { "HTTPS" } else { "HTTP" };
        let rm = if reader { " [Leitura]" } else { "" };
        if truncated {
            tab.set_status_fmt(format_args!(
                "{proto} {code} OK ({} KB trunc.){rm}",
                bytes_len / 1024
            ));
        } else {
            tab.set_status_fmt(format_args!("{proto} {code} OK ({bytes_len} B){rm}"));
        }
    }
}

fn contains_html_ct(ct: &str) -> bool {
    ct.contains("html") || ct.contains("HTML")
}

fn is_image_content_type(ct: &str) -> bool {
    let b = ct.as_bytes();
    b.len() >= 6 && b[..6].eq_ignore_ascii_case(b"image/")
}

#[cfg(target_arch = "mips")]
fn has_html_ext(path: &str) -> bool {
    let b = path.as_bytes();
    (b.len() >= 5 && b[b.len() - 5..].eq_ignore_ascii_case(b".html"))
        || (b.len() >= 4 && b[b.len() - 4..].eq_ignore_ascii_case(b".htm"))
}

fn url_basename(url: &str) -> &str {
    let no_q = url.split(['?', '#']).next().unwrap_or(url);
    let base = no_q.rsplit(['/', ':']).next().unwrap_or(no_q);
    if base.is_empty() { "Imagem" } else { base }
}

fn looks_like_html(body: &[u8]) -> bool {
    let probe = &body[..body.len().min(128)];
    for w in probe.windows(5) {
        if w.eq_ignore_ascii_case(b"<html") || w.eq_ignore_ascii_case(b"<!doc") {
            return true;
        }
    }
    false
}
