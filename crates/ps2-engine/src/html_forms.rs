//! Zero-allocation `#![no_std]` HTML forms (`<form>`, `<input>`, `<button>`) and
//! RFC 3986 / `application/x-www-form-urlencoded` GET/POST submission builder.

use ps2_io::http::resolve_relative_url;

pub const MAX_HTML_FORMS: usize = 8;
pub const MAX_HTML_INPUTS: usize = 24;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormMethod {
    #[default]
    Get,
    Post,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputKind {
    #[default]
    Text,
    Search,
    Password,
    Hidden,
    Checkbox,
    Submit,
}

#[derive(Clone, Copy)]
pub struct HtmlForm {
    pub action: [u8; 160],
    pub action_len: u8,
    pub method: FormMethod,
}

impl HtmlForm {
    pub const EMPTY: Self = Self {
        action: [0; 160],
        action_len: 0,
        method: FormMethod::Get,
    };

    #[inline]
    pub fn action_str(&self) -> &str {
        core::str::from_utf8(&self.action[..self.action_len as usize]).unwrap_or("")
    }
}

#[derive(Clone, Copy)]
pub struct HtmlInput {
    pub form_idx: u8,
    pub kind: InputKind,
    pub name: [u8; 48],
    pub name_len: u8,
    pub value: [u8; 128],
    pub value_len: u8,
    pub placeholder: [u8; 48],
    pub placeholder_len: u8,
    pub line_idx: u16,
    pub checked: bool,
}

impl HtmlInput {
    pub const EMPTY: Self = Self {
        form_idx: 0,
        kind: InputKind::Text,
        name: [0; 48],
        name_len: 0,
        value: [0; 128],
        value_len: 0,
        placeholder: [0; 48],
        placeholder_len: 0,
        line_idx: 0,
        checked: false,
    };

    #[inline]
    pub fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len as usize]).unwrap_or("")
    }

    #[inline]
    pub fn value_str(&self) -> &str {
        core::str::from_utf8(&self.value[..self.value_len as usize]).unwrap_or("")
    }

    #[inline]
    pub fn placeholder_str(&self) -> &str {
        core::str::from_utf8(&self.placeholder[..self.placeholder_len as usize]).unwrap_or("")
    }

    /// Replaces the current text value of this input safely on a UTF-8 boundary.
    pub fn set_value(&mut self, s: &str) {
        let b = s.as_bytes();
        let mut n = b.len().min(self.value.len());
        while n > 0 && !s.is_char_boundary(n) {
            n -= 1;
        }
        self.value[..n].copy_from_slice(&b[..n]);
        self.value_len = n as u8;
    }

    #[inline]
    pub const fn is_editable_text(&self) -> bool {
        matches!(self.kind, InputKind::Text | InputKind::Search | InputKind::Password)
    }
}

/// Encodes `src` using `application/x-www-form-urlencoded` rules into `out[*pos..]`.
pub fn form_urlencode(src: &[u8], out: &mut [u8], pos: &mut usize) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &b in src {
        if *pos >= out.len() {
            break;
        }
        if b == b' ' {
            out[*pos] = b'+';
            *pos += 1;
        } else if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out[*pos] = b;
            *pos += 1;
        } else if *pos + 3 <= out.len() {
            out[*pos] = b'%';
            out[*pos + 1] = HEX[(b >> 4) as usize];
            out[*pos + 2] = HEX[(b & 0x0F) as usize];
            *pos += 3;
        } else {
            break;
        }
    }
}

/// Builds a GET URL or POST `(url, body)` submission for `forms[form_idx]`.
///
/// Returns `Some((method, url_len, body_len))` on success.
pub fn build_form_submission(
    form: &HtmlForm,
    inputs: &[HtmlInput],
    form_idx: usize,
    base_url: &str,
    out_url: &mut [u8],
    out_body: &mut [u8],
) -> Option<(FormMethod, usize, usize)> {
    let action = form.action_str().trim();
    let target_rel = if action.is_empty() { base_url } else { action };
    let mut resolved = [0u8; 256];
    let resolved_url = if target_rel == base_url {
        base_url
    } else {
        resolve_relative_url(base_url, target_rel, &mut resolved)?
    };

    // Strip any fragment `#...` from the submission URL.
    let clean_url = resolved_url.split('#').next().unwrap_or(resolved_url);
    let url_bytes = clean_url.as_bytes();
    if url_bytes.len() > out_url.len() {
        return None;
    }
    out_url[..url_bytes.len()].copy_from_slice(url_bytes);
    let mut url_len = url_bytes.len();

    let mut encoded = [0u8; 512];
    let mut enc_len = 0usize;
    let mut first = true;
    for inp in inputs {
        if usize::from(inp.form_idx) != form_idx || inp.name_len == 0 {
            continue;
        }
        if inp.kind == InputKind::Checkbox && !inp.checked {
            continue;
        }
        if inp.kind == InputKind::Submit {
            continue;
        }
        if !first && enc_len < encoded.len() {
            encoded[enc_len] = b'&';
            enc_len += 1;
        }
        first = false;
        form_urlencode(&inp.name[..inp.name_len as usize], &mut encoded, &mut enc_len);
        if enc_len < encoded.len() {
            encoded[enc_len] = b'=';
            enc_len += 1;
        }
        let val_bytes: &[u8] = if inp.kind == InputKind::Checkbox && inp.value_len == 0 {
            b"on"
        } else {
            &inp.value[..inp.value_len as usize]
        };
        form_urlencode(val_bytes, &mut encoded, &mut enc_len);
    }

    match form.method {
        FormMethod::Get => {
            if enc_len > 0 {
                let sep = if clean_url.contains('?') { b'&' } else { b'?' };
                if url_len < out_url.len() {
                    out_url[url_len] = sep;
                    url_len += 1;
                }
                let take = enc_len.min(out_url.len().saturating_sub(url_len));
                out_url[url_len..url_len + take].copy_from_slice(&encoded[..take]);
                url_len += take;
            }
            Some((FormMethod::Get, url_len, 0))
        }
        FormMethod::Post => {
            let take = enc_len.min(out_body.len());
            out_body[..take].copy_from_slice(&encoded[..take]);
            Some((FormMethod::Post, url_len, take))
        }
    }
}
