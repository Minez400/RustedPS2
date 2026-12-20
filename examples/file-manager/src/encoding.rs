//! UTF-8 / BOM / Latin-1 visual normalization for `#![no_std]` PS2 text viewing and editing.
//!
//! Preserves raw bytes in editor buffers while mapping multi-byte Latin accents (PT-BR / ES)
//! to clean readable ASCII glyphs on the GS 5x7 font without `..` placeholders.

/// Strips an optional UTF-8 BOM (`0xEF 0xBB 0xBF`) from the start of a loaded file slice.
#[inline]
pub fn strip_utf8_bom(raw: &[u8]) -> &[u8] {
    if raw.len() >= 3 && raw[0] == 0xEF && raw[1] == 0xBB && raw[2] == 0xBF {
        &raw[3..]
    } else {
        raw
    }
}

/// Counts visible characters (UTF-8 codepoints) in a slice so cursor columns align with display.
#[inline]
pub fn visible_col_count(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .filter(|&&b| (b & 0xC0) != 0x80)
        .count()
}

/// Steps backward one UTF-8 character boundary from `cursor`.
#[inline]
pub fn prev_char_boundary(bytes: &[u8], cursor: usize) -> usize {
    if cursor == 0 {
        return 0;
    }
    let mut pos = cursor.min(bytes.len()) - 1;
    while pos > 0 && (bytes[pos] & 0xC0) == 0x80 {
        pos -= 1;
    }
    pos
}

/// Steps forward one UTF-8 character boundary from `cursor`.
#[inline]
pub fn next_char_boundary(bytes: &[u8], cursor: usize) -> usize {
    let limit = bytes.len();
    if cursor >= limit {
        return limit;
    }
    let mut pos = cursor + 1;
    while pos < limit && (bytes[pos] & 0xC0) == 0x80 {
        pos += 1;
    }
    pos
}

/// Maps UTF-8 / Latin-1 byte sequences into clean printable 5x7 ASCII characters, returning output len.
pub fn decode_display_ascii(src: &[u8], dst: &mut [u8]) -> usize {
    let mut i = 0usize;
    let mut out = 0usize;
    while i < src.len() && out < dst.len() {
        let b = src[i];
        if b < 0x80 {
            dst[out] = if b == b'\t' {
                b' '
            } else if (0x20..=0x7E).contains(&b) {
                b
            } else {
                b'.'
            };
            i += 1;
            out += 1;
            continue;
        }

        // UTF-8 2-byte Latin-1 Supplement (`U+0080..U+00FF`: C2/C3 + 80..BF)
        if (b == 0xC2 || b == 0xC3) && i + 1 < src.len() && (src[i + 1] & 0xC0) == 0x80 {
            let cp = (((b as u16) & 0x1F) << 6) | ((src[i + 1] as u16) & 0x3F);
            dst[out] = latin1_to_ascii(cp as u8);
            i += 2;
            out += 1;
            continue;
        }

        // UTF-8 3-byte punctuation (`U+2013..U+2026` dashes, quotes, bullets)
        if b == 0xE2 && i + 2 < src.len() && src[i + 1] == 0x80 {
            dst[out] = match src[i + 2] {
                0x93 | 0x94 => b'-',
                0x98 | 0x99 => b'\'',
                0x9C | 0x9D => b'"',
                0xA2 => b'*',
                _ => b'.',
            };
            i += 3;
            out += 1;
            continue;
        }

        // Unknown UTF-8 multi-byte sequence (validated continuation bytes) or single-byte Latin-1 fallback
        if (b & 0xE0) == 0xC0 && i + 1 < src.len() && (src[i + 1] & 0xC0) == 0x80 {
            dst[out] = b'?';
            i += 2;
        } else if (b & 0xF0) == 0xE0
            && i + 2 < src.len()
            && (src[i + 1] & 0xC0) == 0x80
            && (src[i + 2] & 0xC0) == 0x80
        {
            dst[out] = b'?';
            i += 3;
        } else if (b & 0xF8) == 0xF0
            && i + 3 < src.len()
            && (src[i + 1] & 0xC0) == 0x80
            && (src[i + 2] & 0xC0) == 0x80
            && (src[i + 3] & 0xC0) == 0x80
        {
            dst[out] = b'?';
            i += 4;
        } else {
            dst[out] = latin1_to_ascii(b);
            i += 1;
        }
        out += 1;
    }
    out
}

#[inline]
const fn latin1_to_ascii(cp: u8) -> u8 {
    match cp {
        0xC0..=0xC5 => b'A',
        0xC7 => b'C',
        0xC8..=0xCB => b'E',
        0xCC..=0xCF => b'I',
        0xD1 => b'N',
        0xD2..=0xD6 | 0xD8 => b'O',
        0xD9..=0xDC => b'U',
        0xDD => b'Y',
        0xDF => b's',
        0xE0..=0xE5 => b'a',
        0xE7 => b'c',
        0xE8..=0xEB => b'e',
        0xEC..=0xEF => b'i',
        0xF1 => b'n',
        0xF2..=0xF6 | 0xF8 => b'o',
        0xF9..=0xFC => b'u',
        0xFD | 0xFF => b'y',
        0xA0 => b' ',
        0xAA => b'a',
        0xBA => b'o',
        0xAB | 0xBB => b'"',
        _ => b'.',
    }
}
