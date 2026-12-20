//! Zero-allocation `#![no_std]` strict JSON field reader and string unescaper for PlayStation 2.

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    i
}

fn scan_string_end(b: &[u8], start_quote: usize) -> Option<usize> {
    let mut i = start_quote + 1;
    while i < b.len() {
        let ch = b[i];
        if ch < 0x20 {
            return None; // RFC 8259 forbids unescaped control characters in strings
        }
        if ch == b'\\' {
            if i + 1 >= b.len() {
                return None;
            }
            let esc = b[i + 1];
            if esc == b'u' {
                if i + 6 > b.len() || !b[i + 2..i + 6].iter().all(|c| c.is_ascii_hexdigit()) {
                    return None;
                }
                i += 6;
            } else if matches!(esc, b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') {
                i += 2;
            } else {
                return None;
            }
            continue;
        }
        if ch == b'"' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn is_valid_primitive(raw: &[u8]) -> bool {
    if raw == b"true" || raw == b"false" || raw == b"null" {
        return true;
    }
    if raw.is_empty() {
        return false;
    }
    let mut i = 0usize;
    if raw[i] == b'-' {
        i += 1;
        if i >= raw.len() {
            return false;
        }
    }
    if raw[i] == b'0' {
        i += 1;
    } else if raw[i].is_ascii_digit() {
        while i < raw.len() && raw[i].is_ascii_digit() {
            i += 1;
        }
    } else {
        return false;
    }
    if i < raw.len() && raw[i] == b'.' {
        i += 1;
        let frac_start = i;
        while i < raw.len() && raw[i].is_ascii_digit() {
            i += 1;
        }
        if i == frac_start {
            return false;
        }
    }
    if i < raw.len() && matches!(raw[i], b'e' | b'E') {
        i += 1;
        if i < raw.len() && matches!(raw[i], b'+' | b'-') {
            i += 1;
        }
        let exp_start = i;
        while i < raw.len() && raw[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_start {
            return false;
        }
    }
    i == raw.len()
}

fn scan_value_end(b: &[u8], start: usize) -> Option<usize> {
    if start >= b.len() {
        return None;
    }
    match b[start] {
        b'"' => scan_string_end(b, start).map(|e| e + 1),
        b'{' | b'[' => {
            let mut stack = [0u8; 32];
            let mut depth = 0usize;
            let mut i = start;
            while i < b.len() {
                match b[i] {
                    b'"' => {
                        i = scan_string_end(b, i)? + 1;
                        continue;
                    }
                    b'{' => {
                        if depth >= stack.len() {
                            return None;
                        }
                        stack[depth] = b'}';
                        depth += 1;
                    }
                    b'[' => {
                        if depth >= stack.len() {
                            return None;
                        }
                        stack[depth] = b']';
                        depth += 1;
                    }
                    b'}' | b']' => {
                        if depth == 0 || stack[depth - 1] != b[i] {
                            return None;
                        }
                        depth -= 1;
                        if depth == 0 {
                            return Some(i + 1);
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            None
        }
        _ => {
            let mut i = start;
            while i < b.len() && !matches!(b[i], b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n') {
                i += 1;
            }
            if i == start || !is_valid_primitive(&b[start..i]) {
                None
            } else {
                Some(i)
            }
        }
    }
}

/// Extracts the raw JSON value slice for top-level `"key"` inside a JSON object (`{ ... }`),
/// validating strict comma separators and JSON primitive/string/container syntax.
pub fn get_raw<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let b = json.as_bytes();
    let mut i = skip_ws(b, 0);
    if i >= b.len() || b[i] != b'{' {
        return None;
    }
    i = skip_ws(b, i + 1);
    if i >= b.len() || b[i] == b'}' {
        return None;
    }

    let mut found: Option<&'a str> = None;
    loop {
        if i >= b.len() || b[i] != b'"' {
            return None;
        }
        let key_end = scan_string_end(b, i)?;
        let cur_key = core::str::from_utf8(&b[i + 1..key_end]).ok()?;
        i = skip_ws(b, key_end + 1);
        if i >= b.len() || b[i] != b':' {
            return None;
        }
        let val_start = skip_ws(b, i + 1);
        let val_end = scan_value_end(b, val_start)?;
        if found.is_none() && cur_key == key {
            found = Some(core::str::from_utf8(&b[val_start..val_end]).ok()?);
        }
        i = skip_ws(b, val_end);
        if i >= b.len() {
            return None;
        }
        if b[i] == b'}' {
            return found;
        }
        if b[i] != b',' {
            return None;
        }
        i = skip_ws(b, i + 1);
        // Reject trailing comma before `}`.
        if i >= b.len() || b[i] == b'}' {
            return None;
        }
    }
}

/// Extracts a raw (still JSON-escaped) string value for `"key"` without outer quotes.
pub fn get_str<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let raw = get_raw(json, key)?;
    raw.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
}

fn parse_hex4(b: &[u8]) -> Option<u16> {
    if b.len() < 4 {
        return None;
    }
    let mut v = 0u16;
    for &c in &b[..4] {
        let d = match c {
            b'0'..=b'9' => u16::from(c - b'0'),
            b'a'..=b'f' => u16::from(c - b'a' + 10),
            b'A'..=b'F' => u16::from(c - b'A' + 10),
            _ => return None,
        };
        v = (v << 4) | d;
    }
    Some(v)
}

/// Decodes JSON string escapes (`\"`, `\\`, `\/`, `\b`, `\f`, `\n`, `\r`, `\t`, `\uXXXX` + UTF-16
/// surrogate pairs) into `out`, returning the decoded UTF-8 byte length.
pub fn unescape_str(raw: &str, out: &mut [u8]) -> Option<usize> {
    let b = raw.as_bytes();
    let mut i = 0usize;
    let mut w = 0usize;
    while i < b.len() {
        if b[i] != b'\\' {
            if w >= out.len() {
                return None;
            }
            out[w] = b[i];
            w += 1;
            i += 1;
            continue;
        }
        if i + 1 >= b.len() {
            return None;
        }
        let esc = b[i + 1];
        i += 2;
        if esc == b'u' {
            let hi = parse_hex4(b.get(i..i + 4)?)?;
            i += 4;
            let ch = if (0xD800..=0xDBFF).contains(&hi) {
                if b.get(i..i + 2) != Some(b"\\u") {
                    return None;
                }
                i += 2;
                let lo = parse_hex4(b.get(i..i + 4)?)?;
                i += 4;
                if !(0xDC00..=0xDFFF).contains(&lo) {
                    return None;
                }
                let cp = 0x10000 + (((u32::from(hi - 0xD800)) << 10) | u32::from(lo - 0xDC00));
                char::from_u32(cp)?
            } else {
                char::from_u32(u32::from(hi))?
            };
            let mut enc = [0u8; 4];
            let s = ch.encode_utf8(&mut enc).as_bytes();
            if w + s.len() > out.len() {
                return None;
            }
            out[w..w + s.len()].copy_from_slice(s);
            w += s.len();
        } else {
            let mapped = match esc {
                b'"' => b'"',
                b'\\' => b'\\',
                b'/' => b'/',
                b'b' => 0x08,
                b'f' => 0x0C,
                b'n' => b'\n',
                b'r' => b'\r',
                b't' => b'\t',
                _ => return None,
            };
            if w >= out.len() {
                return None;
            }
            out[w] = mapped;
            w += 1;
        }
    }
    Some(w)
}

/// Extracts and unescapes a JSON string value for `"key"` into caller-owned `out`.
pub fn get_str_unescaped<'a>(json: &str, key: &str, out: &'a mut [u8]) -> Option<&'a str> {
    let raw = get_str(json, key)?;
    let n = unescape_str(raw, out)?;
    core::str::from_utf8(&out[..n]).ok()
}

/// Extracts a signed 64-bit integer for `"key"`.
pub fn get_i64(json: &str, key: &str) -> Option<i64> {
    get_raw(json, key)?.parse::<i64>().ok()
}

/// Extracts a boolean value for `"key"`.
pub fn get_bool(json: &str, key: &str) -> Option<bool> {
    match get_raw(json, key)? {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}
