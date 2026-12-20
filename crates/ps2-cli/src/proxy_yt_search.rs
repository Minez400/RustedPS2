//! Pure-Rust YouTube search scraper (`ytInitialData` `videoRenderer` parser) and
//! PlayStation 2 HTML5 YouTube catalog/search page generator for `rps2 proxy`.

use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YtSearchItem {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub duration: String,
}

/// Extracts and validates an 11-character YouTube video ID (or `"demo"`) from a raw ID or URL.
pub fn extract_youtube_id(input: &str) -> Option<String> {
    let s = input.trim();
    if s.eq_ignore_ascii_case("demo") {
        return Some("demo".to_string());
    }
    if is_valid_yt_id(s) {
        return Some(s.to_string());
    }
    // Check `v=<id>` query parameter (`youtube.com/watch?v=...`)
    if let Some(q_idx) = s.find('?') {
        for pair in s[q_idx + 1..].split('&') {
            if let Some(v) = pair.strip_prefix("v=") {
                let id = v.split('#').next().unwrap_or(v);
                if is_valid_yt_id(id) {
                    return Some(id.to_string());
                }
            }
        }
    }
    // Check `youtu.be/<id>` or `/shorts/<id>` or `/embed/<id>`
    for marker in ["youtu.be/", "/shorts/", "/embed/", "/live/"] {
        if let Some(pos) = s.find(marker) {
            let rest = &s[pos + marker.len()..];
            let id = rest.split(['?', '#', '/']).next().unwrap_or("");
            if is_valid_yt_id(id) {
                return Some(id.to_string());
            }
        }
    }
    None
}

#[inline]
pub fn is_valid_yt_id(s: &str) -> bool {
    s.len() == 11
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Searches YouTube via `https://www.youtube.com/results?search_query=...` (zero external tools beyond `curl`).
pub fn search_youtube(query: &str) -> Result<Vec<YtSearchItem>, String> {
    let encoded = percent_encode_query(query.trim());
    let url = format!("https://www.youtube.com/results?search_query={encoded}");
    let out = Command::new("curl")
        .args([
            "-sSL",
            "--max-time",
            "10",
            "-A",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/125.0.0.0 Safari/537.36",
            "-H",
            "Accept-Language: pt-BR,pt;q=0.9,en;q=0.8",
            &url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("falha ao executar curl: {e}"))?;
    if !out.status.success() {
        return Err("falha ao consultar YouTube".to_string());
    }
    let html = String::from_utf8_lossy(&out.stdout);
    Ok(parse_youtube_initial_data(&html, 12))
}

/// Extracts `videoRenderer` search entries from YouTube's `ytInitialData` JSON payload.
pub fn parse_youtube_initial_data(html: &str, max_items: usize) -> Vec<YtSearchItem> {
    let mut items = Vec::new();
    let needle = "\"videoRenderer\":{\"videoId\":\"";
    let mut pos = 0usize;

    while items.len() < max_items {
        let Some(found) = html[pos..].find(needle) else {
            break;
        };
        let id_start = pos + found + needle.len();
        let Some(id_end_rel) = html[id_start..].find('"') else {
            break;
        };
        let id = &html[id_start..id_start + id_end_rel];
        pos = id_start + id_end_rel + 1;

        if !is_valid_yt_id(id) || items.iter().any(|it: &YtSearchItem| it.id == id) {
            continue;
        }

        // Bound metadata search inside this videoRenderer object slice on a UTF-8 char boundary.
        let end_window = html[pos..].find(needle).unwrap_or(html.len() - pos).min(6000);
        let chunk_end = html.floor_char_boundary((pos + end_window).min(html.len()));
        let chunk = &html[pos..chunk_end];

        let title = extract_json_after(chunk, "\"title\":{\"runs\":[{\"text\":\"")
            .unwrap_or_else(|| format!("Video {id}"));
        let channel = extract_json_after(chunk, "\"ownerText\":{\"runs\":[{\"text\":\"")
            .or_else(|| extract_json_after(chunk, "\"longBylineText\":{\"runs\":[{\"text\":\""))
            .unwrap_or_else(|| "YouTube".to_string());
        let duration = extract_json_after(chunk, "\"lengthText\":{\"accessibility\"")
            .and_then(|_| extract_json_after(chunk, "\"lengthText\":"))
            .and_then(|_| extract_length_simple_text(chunk))
            .or_else(|| extract_length_simple_text(chunk))
            .unwrap_or_else(|| "LIVE".to_string());

        items.push(YtSearchItem {
            id: id.to_string(),
            title,
            channel,
            duration,
        });
    }
    items
}

fn extract_length_simple_text(chunk: &str) -> Option<String> {
    let idx = chunk.find("\"lengthText\"")?;
    let end = chunk.floor_char_boundary(chunk.len().min(idx + 320));
    let sub = &chunk[idx..end];
    extract_json_after(sub, "\"simpleText\":\"")
}

fn extract_json_after(haystack: &str, prefix: &str) -> Option<String> {
    let start = haystack.find(prefix)? + prefix.len();
    let bytes = haystack.as_bytes();
    let mut out = String::new();
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            return Some(out);
        }
        if b == b'\\' && i + 1 < bytes.len() {
            i += 1;
            match bytes[i] {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'n' => out.push(' '),
                b'u' if i + 4 < bytes.len() => {
                    if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 5]) {
                        if let Ok(cp) = u32::from_str_radix(hex, 16) {
                            if let Some(c) = char::from_u32(cp) {
                                out.push(c);
                            }
                        }
                    }
                    i += 4;
                }
                other => out.push(other as char),
            }
            i += 1;
        } else {
            let rest = &haystack[i..];
            let Some(ch) = rest.chars().next() else {
                break;
            };
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b == b' ' {
            out.push('+');
        } else if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Parses a YouTube duration label (`"4:32"`, `"1:02:15"`, `"LIVE"`) into total seconds.
pub fn parse_duration_secs(dur: &str) -> u32 {
    let mut total = 0u32;
    let mut parts = 0u32;
    for seg in dur.trim().split(':') {
        let Ok(v) = seg.trim().parse::<u32>() else {
            return 0;
        };
        total = total.saturating_mul(60).saturating_add(v);
        parts += 1;
    }
    if parts >= 2 { total } else { 0 }
}

fn tools_banner(yt_dlp_ok: bool, ffmpeg_ok: bool) -> String {
    if yt_dlp_ok && ffmpeg_ok {
        "<p style=\"color: #16a34a\">Motor de video + audio SPU2 pronto: yt-dlp + ffmpeg detectados (144p/180p/216p + Seek!).</p>".to_string()
    } else {
        let mut missing = Vec::new();
        if !yt_dlp_ok {
            missing.push("yt-dlp");
        }
        if !ffmpeg_ok {
            missing.push("ffmpeg");
        }
        format!(
            "<blockquote><b>Atencao:</b> {} nao encontrado no PC. A busca e o video Demo funcionam agora; \
             para videos reais do YouTube, rode no PowerShell do PC: \
             <code>winget install yt-dlp.yt-dlp Gyan.FFmpeg</code> e reinicie o <code>rps2 proxy</code>.</blockquote>",
            missing.join(" e ")
        )
    }
}

pub fn render_youtube_home_html(yt_dlp_ok: bool, ffmpeg_ok: bool) -> String {
    let banner = tools_banner(yt_dlp_ok, ffmpeg_ok);
    format!(
        "<html><head><title>YouTube PS2 (RustedPS2)</title></head><body>\
         <h1>YouTube para PlayStation 2</h1>\
         <p>Pesquise qualquer video do YouTube ou teste o streaming R2VS ao vivo na tela do PS2!</p>\
         {banner}\
         <form action=\"/yt\" method=\"get\">\
         <input type=\"search\" name=\"q\" placeholder=\"Buscar no YouTube (ex: PlayStation 2)\">\
         <input type=\"submit\" value=\"Buscar no YouTube\">\
         </form><hr>\
         <h2>Teste Rapido &amp; Categorias</h2>\
         <ul>\
         <li><a href=\"/yt-stream?v=demo&amp;q=med&amp;d=40\">[PLAY] Assistir Video Demo R2VS (Audio SPU2 + 180p ao vivo)</a></li>\
         <li><a href=\"/yt?q=PlayStation+2+gameplay\">Buscar: PlayStation 2 gameplay</a></li>\
         <li><a href=\"/yt?q=Retro+games+Brasil\">Buscar: Retro games Brasil</a></li>\
         <li><a href=\"/yt?q=Musica+lo+fi\">Buscar: Musica lo-fi</a></li>\
         <li><a href=\"/yt?q=Noticias+tecnologia\">Buscar: Noticias tecnologia</a></li>\
         </ul>\
         </body></html>"
    )
}

pub fn render_youtube_results_html(
    query: &str,
    items: &[YtSearchItem],
    yt_dlp_ok: bool,
    ffmpeg_ok: bool,
) -> String {
    let q_esc = html_escape(query);
    let banner = tools_banner(yt_dlp_ok, ffmpeg_ok);
    let mut html = format!(
        "<html><head><title>YouTube: {q_esc}</title></head><body>\
         <h1>YouTube: {q_esc}</h1>\
         <form action=\"/yt\" method=\"get\">\
         <input type=\"search\" name=\"q\" value=\"{q_esc}\" placeholder=\"Buscar no YouTube\">\
         <input type=\"submit\" value=\"Buscar\">\
         </form>\
         {banner}\
         <p><a href=\"/yt\">Voltar ao inicio do YouTube</a></p><hr>"
    );

    if items.is_empty() {
        html.push_str("<p>Nenhum video encontrado para esta busca. Tente outro termo.</p>");
    } else {
        for item in items {
            let t = html_escape(&item.title);
            let ch = html_escape(&item.channel);
            let dur = html_escape(&item.duration);
            let dur_s = parse_duration_secs(&item.duration);
            let id = &item.id;
            let link = if dur_s > 0 {
                format!("/yt-stream?v={id}&amp;q=med&amp;d={dur_s}")
            } else {
                format!("/yt-stream?v={id}&amp;q=med")
            };
            html.push_str(&format!(
                "<h2>{t}</h2>\
                 <p>{ch} - Duracao: {dur}</p>\
                 <a href=\"{link}\"><img src=\"https://i.ytimg.com/vi/{id}/mqdefault.jpg\" alt=\"{t}\"></a>\
                 <a href=\"{link}\">Assistir no PS2 ({dur})</a><hr>"
            ));
        }
    }
    html.push_str("</body></html>");
    html
}
