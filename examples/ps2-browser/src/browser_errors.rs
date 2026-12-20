//! Error page rendering, HTTP error mapping, URL normalization, proxy URL builder, and `FixedWriter`.

use core::fmt::Write;

use ps2::net::{HttpError, NetError};

use crate::browser::BrowserState;

impl BrowserState {
    pub(crate) fn handle_http_error(&mut self, slot: usize, err: HttpError, max_cols: usize) {
        self.images.release_if_owner(slot);
        match err {
            HttpError::TlsNotSupported => self.render_error_page(
                426,
                "Servidor Sem Suporte a TLS 1.3",
                "Este servidor aceita apenas TLS legado (1.2 ou anterior). O RustedPS2 implementa TLS 1.3 nativo (RFC 8446).",
                max_cols,
            ),
            HttpError::TlsHostnameMismatch => self.render_error_page(
                495,
                "Certificado TLS Nao Corresponde ao Dominio",
                "O certificado X.509 enviado pelo servidor nao inclui este dominio em SAN/CN.",
                max_cols,
            ),
            HttpError::TlsHandshakeFailed => self.render_error_page(
                525,
                "Falha no Handshake TLS 1.3",
                "Nao foi possivel concluir o aperto de mao criptografico TLS 1.3 com o servidor.",
                max_cols,
            ),
            HttpError::Network(NetError::DnsFailed) => self.render_error_page(
                0,
                "Falha de DNS (Dominio Nao Resolvido)",
                "O servidor DNS nao respondeu ou o dominio nao existe. Verifique se DEV9 -> Ethernet esta no modo Sockets.",
                max_cols,
            ),
            HttpError::Network(NetError::ConnectFailed) | HttpError::Network(NetError::Timeout)
                if self.tabs[slot].url_str().contains("/yt")
                    || self.tabs[slot].url_str().contains("10.0.2.2")
                    || self.tabs[slot].url_str().contains(":8080") =>
            {
                self.render_error_page(
                    502,
                    "Servidor rps2 proxy Nao Encontrado",
                    "1) No PC, abra o PowerShell na pasta do RustedPS2 e rode: target\\release\\rps2.exe proxy --port 8080. 2) Veja o IP exibido (ex: http://192.168.x.x:8080/yt) e digite na barra de URL do PS2 (ele salva automaticamente em browser.ini!). 3) No PCSX2, mantenha Rede (DEV9) -> Ethernet -> Sockets ativo.",
                    max_cols,
                );
            }
            HttpError::Network(NetError::Timeout) => self.render_error_page(
                408,
                "Tempo Esgotado (Timeout)",
                "O servidor demorou muito para responder. Tente recarregar ou testar https://pt.wikipedia.org/wiki/PlayStation_2.",
                max_cols,
            ),
            HttpError::Network(NetError::ConnectFailed) => self.render_error_page(
                502,
                "Conexao Recusada (TCP)",
                "Nao foi possivel abrir socket TCP com este servidor.",
                max_cols,
            ),
            _ => {
                let mut detail_buf = [0u8; 160];
                let mut dlen = 0usize;
                let detail = match err {
                    HttpError::InvalidUrl => {
                        "Endereco URL invalido. Exemplo: https://pt.wikipedia.org/"
                    }
                    HttpError::InvalidResponse => {
                        let tag = ps2::net::Http::last_error_diag();
                        if tag.is_empty() {
                            "Resposta HTTP invalida ou formato nao suportado."
                        } else {
                            let _ = write!(
                                FixedWriter(&mut detail_buf, &mut dlen),
                                "Resposta HTTP invalida ou formato nao suportado (diag: {tag})."
                            );
                            core::str::from_utf8(&detail_buf[..dlen])
                                .unwrap_or("Resposta HTTP invalida ou formato nao suportado.")
                        }
                    }
                    HttpError::TooManyRedirects => {
                        "Muitos redirecionamentos (limite de 5 saltos)."
                    }
                    HttpError::BufferTooSmall => "Resposta maior que o buffer de 1 MB.",
                    _ => "Falha de rede durante o carregamento da pagina.",
                };
                self.render_error_page(0, "Nao Foi Possivel Carregar a Pagina", detail, max_cols);
            }
        }
    }

    pub(crate) fn render_error_page(
        &mut self,
        code: u16,
        title: &str,
        detail: &str,
        max_cols: usize,
    ) {
        let mut buf = [0u8; 896];
        let mut len = 0usize;
        let _ = write!(
            FixedWriter(&mut buf, &mut len),
            "<html><head><title>{title}</title></head><body>\
             <h1>{title}</h1><p>{detail}</p><hr>\
             <h2>Acoes Rapidas</h2>\
             <a href=\"about:home\">Voltar para Speed Dial (Inicio)</a>\
             <a href=\"http://frogfind.com/\">Abrir FrogFind! (Buscador Web HTTP)</a>\
             <a href=\"http://info.cern.ch/\">Testar http://info.cern.ch/</a>\
             <a href=\"about:network\">Abrir Guia de Rede PCSX2 (DEV9)</a>\
             </body></html>"
        );
        let slot = self.active_slot();
        let tab = &mut self.tabs[slot];
        tab.status_code = code;
        tab.doc.parse_html(&buf[..len], max_cols);
        tab.set_status(title);
    }
}

pub fn normalize_user_input<'a>(raw: &str, out: &'a mut [u8]) -> &'a str {
    let s = raw.trim();
    if s.is_empty() {
        return "";
    }
    let has_scheme = s.starts_with("http://")
        || s.starts_with("https://")
        || s.starts_with("about:")
        || s.starts_with("file://");
    if has_scheme {
        let n = copy_utf8_prefix(s, out);
        return core::str::from_utf8(&out[..n]).unwrap_or("");
    }
    let is_domain_like = !s.contains(' ') && (s.contains('.') || s.contains(':'));
    let mut len = 0usize;
    if is_domain_like {
        let _ = write!(FixedWriter(out, &mut len), "http://{s}");
    } else {
        let _ = write!(FixedWriter(out, &mut len), "http://frogfind.com/?q=");
        for &b in s.as_bytes() {
            if len >= out.len() {
                break;
            }
            if b == b' ' {
                out[len] = b'+';
                len += 1;
            } else if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
                out[len] = b;
                len += 1;
            } else if len + 3 <= out.len() {
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                out[len] = b'%';
                out[len + 1] = HEX[(b >> 4) as usize];
                out[len + 2] = HEX[(b & 0xF) as usize];
                len += 3;
            }
        }
    }
    core::str::from_utf8(&out[..len]).unwrap_or("")
}

pub fn copy_utf8_prefix(src: &str, dst: &mut [u8]) -> usize {
    let b = src.as_bytes();
    let mut n = b.len().min(dst.len());
    while n > 0 && !src.is_char_boundary(n) {
        n -= 1;
    }
    dst[..n].copy_from_slice(&b[..n]);
    n
}

/// Formats `<proxy_base>/?url=<percent-encoded target>` for optional `rps2 proxy` requests.
pub fn build_proxied_url<'a>(
    proxy_base: &str,
    target_url: &str,
    out: &'a mut [u8],
) -> Option<&'a str> {
    let base = proxy_base.trim().trim_end_matches('/');
    if base.is_empty() || !(base.starts_with("http://") || base.starts_with("https://")) {
        return None;
    }
    let mut len = 0usize;
    write!(FixedWriter(out, &mut len), "{base}/?url=").ok()?;
    ps2::raw::engine::html_forms::form_urlencode(target_url.as_bytes(), out, &mut len);
    core::str::from_utf8(&out[..len]).ok()
}

pub(crate) struct FixedWriter<'a>(pub(crate) &'a mut [u8], pub(crate) &'a mut usize);

impl Write for FixedWriter<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let b = s.as_bytes();
        let rem = self.0.len().saturating_sub(*self.1);
        let mut n = b.len().min(rem);
        while n > 0 && !s.is_char_boundary(n) {
            n -= 1;
        }
        self.0[*self.1..*self.1 + n].copy_from_slice(&b[..n]);
        *self.1 += n;
        Ok(())
    }
}
