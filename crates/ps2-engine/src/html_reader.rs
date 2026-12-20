//! Zero-allocation `#![no_std]` Reader Mode extractor locating `<article>` or `<main>` content.

use crate::html_util::{find_bytes, find_closing_raw_tag, find_tag_end, trim_ws};

const MIN_READER_TEXT_BYTES: usize = 64;

/// Extracts the primary `<article>` or `<main>` HTML slice if it contains meaningful readable text.
/// Falls back to the full `html` slice so short/simple pages are never emptied.
pub fn extract_main_slice(html: &[u8]) -> &[u8] {
    if let Some(slice) = find_best_container(html, b"article") {
        if estimate_text_bytes(slice) >= MIN_READER_TEXT_BYTES {
            return slice;
        }
    }
    if let Some(slice) = find_best_container(html, b"main") {
        if estimate_text_bytes(slice) >= MIN_READER_TEXT_BYTES {
            return slice;
        }
    }
    html
}

fn raw_skip_name(raw: &[u8]) -> Option<&'static [u8]> {
    if raw.ends_with(b"/") {
        return None;
    }
    [b"script".as_slice(), b"style".as_slice(), b"svg".as_slice()]
        .into_iter()
        .find(|&tag| is_opening_tag(raw, tag))
}

fn find_best_container<'a>(html: &'a [u8], tag: &[u8]) -> Option<&'a [u8]> {
    let mut best: Option<&'a [u8]> = None;
    let mut best_score = 0usize;
    let mut i = 0usize;

    while i < html.len() {
        if html[i] != b'<' {
            i += 1;
            continue;
        }
        if html[i..].starts_with(b"<!--") {
            if let Some(end) = find_bytes(&html[i + 4..], b"-->") {
                i += 4 + end + 3;
                continue;
            }
            break;
        }
        let Some(gt) = find_tag_end(&html[i + 1..]) else {
            break;
        };
        let raw = trim_ws(&html[i + 1..i + 1 + gt]);
        let after_open = i + gt + 2;
        if let Some(skip) = raw_skip_name(raw) {
            if let Some(after) = find_closing_raw_tag(&html[after_open..], skip) {
                i = after_open + after;
                continue;
            }
            break;
        }
        if is_opening_tag(raw, tag) && !raw.ends_with(b"/") {
            if let Some(end) = find_matching_close(html, after_open, tag) {
                let slice = &html[after_open..end];
                let score = estimate_text_bytes(slice);
                if score > best_score {
                    best_score = score;
                    best = Some(slice);
                }
                i = end;
                continue;
            }
        }
        i = after_open;
    }

    best
}

fn is_opening_tag(raw: &[u8], tag: &[u8]) -> bool {
    if raw.len() < tag.len() || raw[0] == b'/' {
        return false;
    }
    if !raw[..tag.len()].eq_ignore_ascii_case(tag) {
        return false;
    }
    raw.len() == tag.len() || matches!(raw[tag.len()], b' ' | b'\t' | b'\r' | b'\n' | b'/')
}

fn is_closing_tag(raw: &[u8], tag: &[u8]) -> bool {
    if raw.len() < tag.len() + 1 || raw[0] != b'/' {
        return false;
    }
    let name = trim_ws(&raw[1..]);
    name.len() >= tag.len()
        && name[..tag.len()].eq_ignore_ascii_case(tag)
        && (name.len() == tag.len() || matches!(name[tag.len()], b' ' | b'\t' | b'\r' | b'\n'))
}

fn find_matching_close(html: &[u8], start: usize, tag: &[u8]) -> Option<usize> {
    let mut depth = 1usize;
    let mut i = start;
    while i < html.len() {
        if html[i] != b'<' {
            i += 1;
            continue;
        }
        if html[i..].starts_with(b"<!--") {
            if let Some(end) = find_bytes(&html[i + 4..], b"-->") {
                i += 4 + end + 3;
                continue;
            }
            break;
        }
        let Some(gt) = find_tag_end(&html[i + 1..]) else {
            break;
        };
        let raw = trim_ws(&html[i + 1..i + 1 + gt]);
        let after = i + gt + 2;
        if let Some(skip) = raw_skip_name(raw) {
            if let Some(end_raw) = find_closing_raw_tag(&html[after..], skip) {
                i = after + end_raw;
                continue;
            }
            break;
        }
        if is_opening_tag(raw, tag) && !raw.ends_with(b"/") {
            depth += 1;
        } else if is_closing_tag(raw, tag) {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i = after;
    }
    Some(html.len())
}

fn estimate_text_bytes(slice: &[u8]) -> usize {
    let mut i = 0usize;
    let mut count = 0usize;
    while i < slice.len() {
        if slice[i] == b'<' {
            if slice[i..].starts_with(b"<!--") {
                if let Some(end) = find_bytes(&slice[i + 4..], b"-->") {
                    i += 4 + end + 3;
                    continue;
                }
                break;
            }
            let Some(gt) = find_tag_end(&slice[i + 1..]) else {
                break;
            };
            let raw = trim_ws(&slice[i + 1..i + 1 + gt]);
            i += gt + 2;
            if let Some(skip) = raw_skip_name(raw) {
                if let Some(end_raw) = find_closing_raw_tag(&slice[i..], skip) {
                    i += end_raw;
                } else {
                    break;
                }
            }
            continue;
        }
        if slice[i] > b' ' {
            count += 1;
        }
        i += 1;
    }
    count
}
