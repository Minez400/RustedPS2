//! Pure zero-allocation helpers for HTML tag scanning, attribute extraction,
//! numeric/named HTML5 entity decoding, and UTF-8 PT-BR character preservation.

pub(crate) fn trim_ws(mut b: &[u8]) -> &[u8] {
    while let Some(&f) = b.first() {
        if matches!(f, b' ' | b'\t' | b'\r' | b'\n') {
            b = &b[1..];
        } else {
            break;
        }
    }
    while let Some(&l) = b.last() {
        if matches!(l, b' ' | b'\t' | b'\r' | b'\n') {
            b = &b[..b.len() - 1];
        } else {
            break;
        }
    }
    b
}

pub(crate) fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len()).find(|&i| &haystack[i..i + needle.len()] == needle)
}

/// Finds the byte offset of the closing `>` of an HTML tag starting immediately after `<`,
/// ignoring `>` characters inside quoted attribute values (`"..."` or `'...'`).
pub(crate) fn find_tag_end(after_lt: &[u8]) -> Option<usize> {
    let mut quote: Option<u8> = None;
    let mut expect_val = false;
    for (idx, &b) in after_lt.iter().enumerate() {
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'>' => return Some(idx),
            b'=' => expect_val = true,
            b'"' | b'\'' if expect_val => {
                quote = Some(b);
                expect_val = false;
            }
            b' ' | b'\t' | b'\r' | b'\n' => {}
            _ => expect_val = false,
        }
    }
    None
}

pub(crate) fn find_closing_raw_tag(haystack: &[u8], tag: &[u8]) -> Option<usize> {
    let mut i = 0usize;
    while i + 2 + tag.len() < haystack.len() {
        if haystack[i] == b'<'
            && haystack[i + 1] == b'/'
            && haystack[i + 2..i + 2 + tag.len()].eq_ignore_ascii_case(tag)
        {
            let mut j = i + 2 + tag.len();
            while j < haystack.len() && matches!(haystack[j], b' ' | b'\t' | b'\r' | b'\n') {
                j += 1;
            }
            if j < haystack.len() && haystack[j] == b'>' {
                return Some(j + 1);
            }
        }
        i += 1;
    }
    None
}

/// Returns `true` if boolean attribute `attr` (e.g. `hidden`, `checked`) is present in `tag`.
pub(crate) fn has_bool_attr(tag: &[u8], attr: &[u8]) -> bool {
    let mut i = 0usize;
    while i < tag.len() && !matches!(tag[i], b' ' | b'\t' | b'\r' | b'\n' | b'/') {
        i += 1;
    }
    while i < tag.len() {
        while i < tag.len() && matches!(tag[i], b' ' | b'\t' | b'\r' | b'\n' | b'/') {
            i += 1;
        }
        if i >= tag.len() {
            break;
        }
        let name_start = i;
        while i < tag.len() && !matches!(tag[i], b'=' | b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>')
        {
            i += 1;
        }
        let name = &tag[name_start..i];
        while i < tag.len() && matches!(tag[i], b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        let has_eq = i < tag.len() && tag[i] == b'=';
        if name.eq_ignore_ascii_case(attr) {
            if !has_eq {
                return true;
            }
            // Also accept `hidden=""` or `hidden="hidden"` / `checked="checked"`.
            return extract_attr(tag, attr).is_some_and(|v| !v.eq_ignore_ascii_case(b"false"));
        }
        if has_eq {
            i += 1;
            while i < tag.len() && matches!(tag[i], b' ' | b'\t' | b'\r' | b'\n') {
                i += 1;
            }
            if i < tag.len() && (tag[i] == b'"' || tag[i] == b'\'') {
                let q = tag[i];
                i += 1;
                while i < tag.len() && tag[i] != q {
                    i += 1;
                }
                if i < tag.len() {
                    i += 1;
                }
            } else {
                while i < tag.len() && !matches!(tag[i], b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>')
                {
                    i += 1;
                }
            }
        } else if i == name_start {
            i += 1;
        }
    }
    false
}

pub(crate) fn extract_attr<'a>(tag: &'a [u8], attr: &[u8]) -> Option<&'a [u8]> {
    let mut i = 0usize;
    while i < tag.len() && !matches!(tag[i], b' ' | b'\t' | b'\r' | b'\n' | b'/') {
        i += 1;
    }
    while i < tag.len() {
        while i < tag.len() && matches!(tag[i], b' ' | b'\t' | b'\r' | b'\n' | b'/') {
            i += 1;
        }
        if i >= tag.len() {
            break;
        }
        let name_start = i;
        while i < tag.len() && !matches!(tag[i], b'=' | b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>')
        {
            i += 1;
        }
        let name = &tag[name_start..i];
        while i < tag.len() && matches!(tag[i], b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        if i >= tag.len() || tag[i] != b'=' {
            if i == name_start {
                i += 1;
            }
            continue;
        }
        i += 1;
        while i < tag.len() && matches!(tag[i], b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        if i >= tag.len() {
            break;
        }
        let val = if tag[i] == b'"' || tag[i] == b'\'' {
            let q = tag[i];
            let start = i + 1;
            let end = tag[start..].iter().position(|&b| b == q)?;
            i = start + end + 1;
            &tag[start..start + end]
        } else {
            let start = i;
            let end = tag[start..]
                .iter()
                .position(|&b| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>'))
                .unwrap_or(tag.len() - start);
            i = start + end;
            &tag[start..start + end]
        };
        if name.eq_ignore_ascii_case(attr) {
            return Some(val);
        }
    }
    None
}

/// Decodes an HTML attribute value into `dst` (preserving valid UTF-8 PT-BR accents for display text).
pub(crate) fn copy_attr_decoded(raw: &[u8], dst: &mut [u8]) -> usize {
    let trimmed = trim_ws(raw);
    let mut i = 0usize;
    let mut n = 0usize;
    while i < trimmed.len() && n < dst.len() {
        let (ch, adv) = decode_html_char(&trimmed[i..]);
        i += adv;
        if let Some(c) = ch {
            let mut enc = [0u8; 4];
            let s = c.encode_utf8(&mut enc);
            if n + s.len() <= dst.len() {
                dst[n..n + s.len()].copy_from_slice(s.as_bytes());
                n += s.len();
            } else {
                break;
            }
        }
    }
    n
}

/// Decodes a single HTML character (entity, UTF-8 multibyte, or ASCII/raw byte),
/// preserving PT-BR accented characters supported by the built-in GS font.
pub(crate) fn decode_html_char(src: &[u8]) -> (Option<char>, usize) {
    let b0 = src[0];
    if b0 == b'&' {
        let (ch, adv) = decode_entity_char(src);
        return (Some(ch), adv);
    }
    if b0 < 0x80 {
        let ch = if matches!(b0, b'\t' | b'\r' | b'\n') || (0x20..=0x7E).contains(&b0) {
            Some(b0 as char)
        } else {
            None
        };
        return (ch, 1);
    }
    decode_utf8_or_latin1(src)
}

fn decode_utf8_or_latin1(src: &[u8]) -> (Option<char>, usize) {
    let b0 = src[0];
    let is_cont = |idx: usize| idx < src.len() && (src[idx] & 0xC0) == 0x80;
    if (0xF0..=0xF7).contains(&b0) && is_cont(1) && is_cont(2) && is_cont(3) {
        return (Some(' '), 4);
    }
    if (0xE0..=0xEF).contains(&b0) && is_cont(1) && is_cont(2) {
        let cp = ((u32::from(b0 & 0x0F)) << 12)
            | ((u32::from(src[1] & 0x3F)) << 6)
            | u32::from(src[2] & 0x3F);
        return (map_unicode_to_display(cp), 3);
    }
    if (0xC2..=0xDF).contains(&b0) && is_cont(1) {
        let cp = ((u32::from(b0 & 0x1F)) << 6) | u32::from(src[1] & 0x3F);
        return (map_unicode_to_display(cp), 2);
    }
    // Single raw ISO-8859-1 / invalid high byte: map to ASCII fallback without swallowing next byte.
    let ascii = fold_latin1_byte_to_ascii(b0);
    (ascii.map(|b| b as char), 1)
}

fn fold_latin1_byte_to_ascii(b: u8) -> Option<u8> {
    match b {
        0xC0..=0xC5 => Some(b'A'),
        0xC7 => Some(b'C'),
        0xC8..=0xCB => Some(b'E'),
        0xCC..=0xCF => Some(b'I'),
        0xD1 => Some(b'N'),
        0xD2..=0xD6 => Some(b'O'),
        0xD9..=0xDC => Some(b'U'),
        0xE0..=0xE5 => Some(b'a'),
        0xE7 => Some(b'c'),
        0xE8..=0xEB => Some(b'e'),
        0xEC..=0xEF => Some(b'i'),
        0xF1 => Some(b'n'),
        0xF2..=0xF6 => Some(b'o'),
        0xF9..=0xFC => Some(b'u'),
        _ => None,
    }
}

/// Maps any Unicode codepoint to a printable ASCII or supported PT-BR UTF-8 character.
pub(crate) fn map_unicode_to_display(cp: u32) -> Option<char> {
    if (0x20..=0x7E).contains(&cp) {
        return char::from_u32(cp);
    }
    match cp {
        0x00A0 => Some(' '),
        0x00A9 => Some('c'),
        0x00AB | 0x00BB => Some('"'),
        0x00B0 | 0x00BA | 0x00AA => Some('°'),
        0x00B7 | 0x2022 => Some('•'),
        // Supported PT-BR accented glyphs in `ps2-engine::font` (`slots 64..80`)
        0x00C0 | 0x00E0 => char::from_u32(cp), // À à
        0x00C1 | 0x00E1 => char::from_u32(cp), // Á á
        0x00C2 | 0x00E2 => char::from_u32(cp), // Â â
        0x00C3 | 0x00E3 => char::from_u32(cp), // Ã ã
        0x00C7 | 0x00E7 => char::from_u32(cp), // Ç ç
        0x00C9 | 0x00E9 => char::from_u32(cp), // É é
        0x00CA | 0x00EA => char::from_u32(cp), // Ê ê
        0x00CD | 0x00ED => char::from_u32(cp), // Í í
        0x00D1 | 0x00F1 => char::from_u32(cp), // Ñ ñ
        0x00D3 | 0x00F3 => char::from_u32(cp), // Ó ó
        0x00D4 | 0x00F4 => char::from_u32(cp), // Ô ô
        0x00D5 | 0x00F5 => char::from_u32(cp), // Õ õ
        0x00DA | 0x00FA => char::from_u32(cp), // Ú ú
        0x00DC | 0x00FC => char::from_u32(cp), // Ü ü
        // Other Latin-1 vowels fold cleanly to ASCII
        0x00C4 | 0x00C5 => Some('A'),
        0x00E4 | 0x00E5 => Some('a'),
        0x00C8 | 0x00CB => Some('E'),
        0x00E8 | 0x00EB => Some('e'),
        0x00CC | 0x00CE | 0x00CF => Some('I'),
        0x00EC | 0x00EE | 0x00EF => Some('i'),
        0x00D2 | 0x00D6 => Some('O'),
        0x00F2 | 0x00F6 => Some('o'),
        0x00D9 | 0x00DB => Some('U'),
        0x00F9 | 0x00FB => Some('u'),
        // Typographic punctuation
        0x2013 | 0x2014 | 0x2212 => Some('-'),
        0x2018 | 0x2019 | 0x2032 => Some('\''),
        0x201C | 0x201D | 0x2033 => Some('"'),
        0x2026 => Some('.'),
        _ => Some(' '),
    }
}

fn decode_entity_char(src: &[u8]) -> (char, usize) {
    let max_scan = src.len().min(12);
    let Some(semi) = src[..max_scan].iter().position(|&b| b == b';') else {
        return ('&', 1);
    };
    let ent = &src[1..semi];
    if ent.is_empty() {
        return ('&', 1);
    }
    if ent[0] == b'#' {
        if let Some(cp) = parse_numeric_entity(&ent[1..]) {
            return (map_unicode_to_display(cp).unwrap_or(' '), semi + 1);
        }
        return ('&', 1);
    }
    if !ent.iter().all(u8::is_ascii_alphanumeric) {
        return ('&', 1);
    }
    if let Some(ch) = lookup_named_entity(ent) {
        (ch, semi + 1)
    } else {
        ('&', 1)
    }
}

fn parse_numeric_entity(digits: &[u8]) -> Option<u32> {
    if digits.is_empty() {
        return None;
    }
    let (radix, body) = if digits[0] == b'x' || digits[0] == b'X' {
        (16u32, &digits[1..])
    } else {
        (10u32, digits)
    };
    if body.is_empty() {
        return None;
    }
    let mut val = 0u32;
    for &b in body {
        let d = match b {
            b'0'..=b'9' => u32::from(b - b'0'),
            b'a'..=b'f' if radix == 16 => u32::from(b - b'a' + 10),
            b'A'..=b'F' if radix == 16 => u32::from(b - b'A' + 10),
            _ => return None,
        };
        val = val.checked_mul(radix)?.checked_add(d)?;
    }
    Some(val)
}

fn lookup_named_entity(ent: &[u8]) -> Option<char> {
    match ent {
        b"amp" | b"AMP" => Some('&'),
        b"lt" | b"LT" => Some('<'),
        b"gt" | b"GT" => Some('>'),
        b"quot" | b"QUOT" => Some('"'),
        b"apos" => Some('\''),
        b"nbsp" => Some(' '),
        b"mdash" | b"ndash" | b"minus" => Some('-'),
        b"lsquo" | b"rsquo" => Some('\''),
        b"ldquo" | b"rdquo" | b"laquo" | b"raquo" => Some('"'),
        b"bull" | b"middot" => Some('•'),
        b"deg" | b"ordm" | b"ordf" => Some('°'),
        b"copy" => Some('c'),
        b"hellip" => Some('.'),
        b"aacute" => Some('á'),
        b"Aacute" => Some('Á'),
        b"agrave" => Some('à'),
        b"Agrave" => Some('À'),
        b"acirc" => Some('â'),
        b"Acirc" => Some('Â'),
        b"atilde" => Some('ã'),
        b"Atilde" => Some('Ã'),
        b"ccedil" => Some('ç'),
        b"Ccedil" => Some('Ç'),
        b"eacute" => Some('é'),
        b"Eacute" => Some('É'),
        b"ecirc" => Some('ê'),
        b"Ecirc" => Some('Ê'),
        b"iacute" => Some('í'),
        b"Iacute" => Some('Í'),
        b"ntilde" => Some('ñ'),
        b"Ntilde" => Some('Ñ'),
        b"oacute" => Some('ó'),
        b"Oacute" => Some('Ó'),
        b"ocirc" => Some('ô'),
        b"Ocirc" => Some('Ô'),
        b"otilde" => Some('õ'),
        b"Otilde" => Some('Õ'),
        b"uacute" => Some('ú'),
        b"Uacute" => Some('Ú'),
        b"uuml" => Some('ü'),
        b"Uuml" => Some('Ü'),
        _ => None,
    }
}

/// Parses a non-negative integer pixel attribute (`width="1"` / `width="1px"`).
pub(crate) fn parse_attr_u16(raw: &[u8]) -> Option<u16> {
    let s = trim_ws(raw);
    let mut val = 0u32;
    let mut seen = false;
    for &b in s {
        if b.is_ascii_digit() {
            val = val.saturating_mul(10).saturating_add(u32::from(b - b'0'));
            seen = true;
        } else {
            break;
        }
    }
    if seen { Some(val.min(u32::from(u16::MAX)) as u16) } else { None }
}

/// Builds a concise fallback display label `[IMG: <alt or filename>]` for an `<img>` element.
pub(crate) fn format_image_placeholder(alt: &[u8], src: &[u8], out: &mut [u8; 96]) -> usize {
    let mut n = 0usize;
    let prefix = b"[IMG: ";
    out[..prefix.len()].copy_from_slice(prefix);
    n += prefix.len();

    let label = if !alt.is_empty() {
        alt
    } else {
        let no_q = src.split(|&b| b == b'?' || b == b'#').next().unwrap_or(src);
        let base = no_q.rsplit(|&b| b == b'/' || b == b':').next().unwrap_or(no_q);
        if base.is_empty() { b"imagem" } else { base }
    };

    let mut take = label.len().min(out.len().saturating_sub(n + 1));
    while take > 0 && take < label.len() && (label[take] & 0xC0) == 0x80 {
        take -= 1;
    }
    out[n..n + take].copy_from_slice(&label[..take]);
    n += take;
    if n < out.len() {
        out[n] = b']';
        n += 1;
    }
    n
}
