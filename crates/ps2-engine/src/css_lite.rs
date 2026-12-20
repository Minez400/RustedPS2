//! Zero-allocation `#![no_std]` CSS-Lite inline style parser for PlayStation 2 HTML rendering.
//! Supports `display: none`, `visibility: hidden`, `color`, `background-color`, and `text-align`.

use crate::html_util::trim_ws;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InlineStyle {
    pub hidden: bool,
    pub fg: Option<[u8; 3]>,
    pub bg: Option<[u8; 3]>,
    pub align: TextAlign,
}

/// Parses an HTML `style="..."` attribute into a compact [`InlineStyle`].
pub fn parse_inline_style(style_attr: &[u8]) -> InlineStyle {
    let mut out = InlineStyle::default();
    for decl in style_attr.split(|&b| b == b';') {
        let decl = trim_ws(decl);
        let Some(colon) = decl.iter().position(|&b| b == b':') else {
            continue;
        };
        let prop = trim_ws(&decl[..colon]);
        let mut val = trim_ws(&decl[colon + 1..]);
        if let Some(imp) = find_important(val) {
            val = trim_ws(&val[..imp]);
        }
        if prop.eq_ignore_ascii_case(b"display") {
            if val.eq_ignore_ascii_case(b"none") {
                out.hidden = true;
            }
        } else if prop.eq_ignore_ascii_case(b"visibility") {
            if val.eq_ignore_ascii_case(b"hidden") || val.eq_ignore_ascii_case(b"collapse") {
                out.hidden = true;
            }
        } else if prop.eq_ignore_ascii_case(b"color") {
            if let Some(c) = parse_hex_or_rgb_color(val) {
                out.fg = Some(c);
            }
        } else if prop.eq_ignore_ascii_case(b"background-color")
            || prop.eq_ignore_ascii_case(b"background")
        {
            if let Some(c) = parse_hex_or_rgb_color(val) {
                out.bg = Some(c);
            }
        } else if prop.eq_ignore_ascii_case(b"text-align") {
            if val.eq_ignore_ascii_case(b"center") {
                out.align = TextAlign::Center;
            } else if val.eq_ignore_ascii_case(b"right") {
                out.align = TextAlign::Right;
            } else if val.eq_ignore_ascii_case(b"left") {
                out.align = TextAlign::Left;
            }
        }
    }
    out
}

fn find_important(val: &[u8]) -> Option<usize> {
    val.iter().position(|&b| b == b'!')
}

/// Parses `#rgb`, `#rrggbb`, `rgb(r, g, b)`, `rgba(r, g, b, a)`, or standard CSS named colors.
pub fn parse_hex_or_rgb_color(raw: &[u8]) -> Option<[u8; 3]> {
    let val = trim_ws(raw);
    if val.is_empty() {
        return None;
    }
    if val[0] == b'#' {
        let hex = &val[1..];
        if hex.len() == 3 || hex.len() == 4 {
            let r = hex_digit(hex[0])?;
            let g = hex_digit(hex[1])?;
            let b = hex_digit(hex[2])?;
            if hex.len() == 4 {
                let _ = hex_digit(hex[3])?;
            }
            return Some([r * 17, g * 17, b * 17]);
        }
        if hex.len() == 6 || hex.len() == 8 {
            let r = (hex_digit(hex[0])? << 4) | hex_digit(hex[1])?;
            let g = (hex_digit(hex[2])? << 4) | hex_digit(hex[3])?;
            let b = (hex_digit(hex[4])? << 4) | hex_digit(hex[5])?;
            if hex.len() == 8 {
                let _ = hex_digit(hex[6])?;
                let _ = hex_digit(hex[7])?;
            }
            return Some([r, g, b]);
        }
        return None;
    }

    if val.len() >= 10
        && (val[..4].eq_ignore_ascii_case(b"rgb(") || val[..5].eq_ignore_ascii_case(b"rgba("))
    {
        let open = val.iter().position(|&b| b == b'(')?;
        let close = val[open + 1..].iter().position(|&b| b == b')')?;
        let inner = &val[open + 1..open + 1 + close];
        let mut parts = [0u8; 3];
        let mut count = 0usize;
        for tok in inner.split(|&b| b == b',' || b == b' ') {
            let t = trim_ws(tok);
            if t.is_empty() {
                continue;
            }
            if count < 3 {
                parts[count] = parse_u8_clamped(t)?;
                count += 1;
            }
        }
        if count == 3 {
            return Some(parts);
        }
        return None;
    }

    parse_named_color(val)
}

#[inline]
fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_u8_clamped(tok: &[u8]) -> Option<u8> {
    let mut v = 0u32;
    let mut seen = false;
    for &b in tok {
        if b.is_ascii_digit() {
            v = v.saturating_mul(10).saturating_add(u32::from(b - b'0'));
            seen = true;
        } else {
            return None;
        }
    }
    if seen { Some(v.min(255) as u8) } else { None }
}

fn parse_named_color(name: &[u8]) -> Option<[u8; 3]> {
    const TABLE: &[(&[u8], [u8; 3])] = &[
        (b"black", [0, 0, 0]),
        (b"white", [255, 255, 255]),
        (b"red", [220, 38, 38]),
        (b"green", [22, 163, 74]),
        (b"blue", [37, 99, 235]),
        (b"yellow", [234, 179, 8]),
        (b"orange", [234, 88, 12]),
        (b"purple", [147, 51, 234]),
        (b"gray", [115, 115, 115]),
        (b"grey", [115, 115, 115]),
        (b"silver", [192, 192, 192]),
        (b"navy", [30, 58, 138]),
        (b"teal", [13, 148, 136]),
        (b"maroon", [128, 0, 0]),
        (b"olive", [128, 128, 0]),
        (b"crimson", [220, 20, 60]),
    ];
    for &(k, rgb) in TABLE {
        if name.eq_ignore_ascii_case(k) {
            return Some(rgb);
        }
    }
    None
}
