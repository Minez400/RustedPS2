//! Optional local PC Turbo Proxy (`rps2 proxy`) for `ps2-browser`.
//!
//! Transcodes heavy/modern images (`WebP`/`AVIF`/`PNG`/`JPEG` > 256px) into compact
//! Baseline JPEGs and optionally strips `<script>`/`<style>`/`<svg>` bloat from HTML pages.
//! When unused, `ps2-browser` runs 100% standalone on the PlayStation 2.

use std::io::{Cursor, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;

pub use crate::proxy_http::{is_safe_public_url, parse_proxy_query_url};
use crate::proxy_http::{find_header_end, write_http_response};
use crate::proxy_r2vs::find_media_tool;
use crate::proxy_yt::handle_youtube_route;

fn detect_local_lan_ip() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("1.1.1.1:80").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    (ip.is_ipv4() && !ip.is_loopback()).then(|| ip.to_string())
}

fn seed_browser_ini_if_missing(lan_base: &str) {
    let base = crate::builder::find_workspace_root().unwrap_or_else(|_| PathBuf::from("."));
    let elf_dir = base.join("examples/ps2-browser/target/mipsel-sony-ps2-llvm/release");
    if !elf_dir.is_dir() {
        return;
    }
    let ini_path = elf_dir.join("browser.ini");
    let needs_seed = std::fs::read_to_string(&ini_path)
        .map(|txt| !txt.contains("proxy_url=http"))
        .unwrap_or(true);
    if needs_seed {
        let content = format!(
            "# RustedPS2 Browser Configuration (auto-detected LAN proxy)\n\
             homepage=about:home\n\
             light_theme=true\n\
             reader_mode=false\n\
             load_images=true\n\
             proxy_url={lan_base}\n"
        );
        let _ = std::fs::write(&ini_path, content);
    }
}

/// Starts the blocking local proxy server listening on `0.0.0.0:<port>`.
pub fn run_proxy(port: u16, default_readability: bool) -> Result<String, String> {
    let addr = format!("0.0.0.0:{port}");
    let listener = TcpListener::bind(&addr)
        .map_err(|e| format!("failed to bind rps2 proxy on {addr}: {e}"))?;
    let lan_ip = detect_local_lan_ip().unwrap_or_else(|| "127.0.0.1".to_string());
    let lan_base = format!("http://{lan_ip}:{port}");
    let yt_dlp_ok = find_media_tool("yt-dlp").is_some();
    let ffmpeg_ok = find_media_tool("ffmpeg").is_some();

    seed_browser_ini_if_missing(&lan_base);

    println!("RustedPS2 Turbo Proxy & YouTube Streamer listening on http://{addr}");
    println!("  PCSX2 / PS2 LAN URL : {lan_base}");
    println!("  YouTube PS2 Portal  : {lan_base}/yt");
    println!(
        "  Video Engines       : yt-dlp={}  ffmpeg={}",
        if yt_dlp_ok { "OK" } else { "MISSING" },
        if ffmpeg_ok { "OK" } else { "MISSING" }
    );
    if !yt_dlp_ok || !ffmpeg_ok {
        println!("  Install tip         : winget install yt-dlp.yt-dlp Gyan.FFmpeg");
    }
    println!(
        "  Readability         : {}",
        if default_readability { "ON" } else { "per-request (X-PS2-Readability: 1)" }
    );
    println!("  Press Ctrl+C to stop.");

    for incoming in listener.incoming() {
        let Ok(stream) = incoming else {
            continue;
        };
        thread::spawn(move || {
            let _ = handle_client(stream, default_readability);
        });
    }
    Ok("Proxy stopped".to_string())
}

fn handle_client(mut stream: TcpStream, default_readability: bool) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(6)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    let mut req_buf = [0u8; 4096];
    let mut n = 0usize;
    while n < req_buf.len() {
        let got = stream.read(&mut req_buf[n..])?;
        if got == 0 {
            break;
        }
        n += got;
        if find_header_end(&req_buf[..n]).is_some() {
            break;
        }
    }
    if n == 0 {
        return Ok(());
    }
    let req_str = String::from_utf8_lossy(&req_buf[..n]);
    let mut parts = req_str.lines().next().unwrap_or("").split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    if method != "GET" {
        return write_http_response(&mut stream, 405, "text/plain", b"Only GET supported");
    }

    if handle_youtube_route(&mut stream, path)? {
        return Ok(());
    }

    let mut max_img: u32 = 256;
    let mut readability = default_readability;
    for line in req_str.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            let kt = k.trim();
            let vt = v.trim();
            if kt.eq_ignore_ascii_case("X-PS2-Max-Img") {
                if let Ok(parsed) = vt.parse::<u32>() {
                    max_img = parsed.clamp(64, 512);
                }
            } else if kt.eq_ignore_ascii_case("X-PS2-Readability") && vt == "1" {
                readability = true;
            }
        }
    }

    let Some(target_url) = parse_proxy_query_url(path) else {
        let home = b"<html><head><title>RustedPS2 Turbo Proxy</title></head><body>\
            <h1>RustedPS2 Turbo Proxy Ativo</h1>\
            <p>Configure proxy_url em browser.ini (ex: http://10.0.2.2:8080) para acelerar sites pesados e transcodificar WebP/AVIF.</p>\
            </body></html>";
        return write_http_response(&mut stream, 200, "text/html; charset=utf-8", home);
    };

    if !is_safe_public_url(&target_url) {
        return write_http_response(&mut stream, 403, "text/plain", b"Blocked target URL");
    }

    match fetch_upstream_via_curl(&target_url) {
        Ok((ct, body)) => {
            if is_image_payload(&ct, &body) {
                if let Some(jpeg) = transcode_image_to_baseline_jpeg(&body, max_img) {
                    return write_http_response(&mut stream, 200, "image/jpeg", &jpeg);
                }
                return write_http_response(&mut stream, 200, &ct, &body);
            }
            if ct.to_ascii_lowercase().contains("html") && readability {
                let slim = strip_heavy_html_blocks(&body);
                return write_http_response(&mut stream, 200, "text/html; charset=utf-8", &slim);
            }
            write_http_response(&mut stream, 200, &ct, &body)
        }
        Err(msg) => write_http_response(&mut stream, 502, "text/plain", msg.as_bytes()),
    }
}

fn resolve_redirect_url(base: &str, location: &str) -> Option<String> {
    let loc = location.trim();
    if loc.is_empty() {
        return None;
    }
    let lower = loc.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(loc.to_string());
    }
    let scheme_end = base.find("://")?;
    let scheme = &base[..scheme_end];
    if let Some(after_slashes) = loc.strip_prefix("//") {
        return Some(format!("{scheme}://{after_slashes}"));
    }
    let after_scheme = &base[scheme_end + 3..];
    let origin_end = after_scheme
        .find(['/', '?', '#'])
        .map(|p| scheme_end + 3 + p)
        .unwrap_or(base.len());
    let origin = &base[..origin_end];
    if loc.starts_with('/') {
        return Some(format!("{origin}{loc}"));
    }
    let path_base = base[..base.find(['?', '#']).unwrap_or(base.len())]
        .rsplit_once('/')
        .map(|(dir, _)| dir)
        .unwrap_or(origin);
    Some(format!("{path_base}/{loc}"))
}

fn verify_host_resolves_public(url: &str) -> Result<(), String> {
    use std::net::ToSocketAddrs;
    let (scheme, rest) = if let Some(r) = url.strip_prefix("https://").or_else(|| url.strip_prefix("HTTPS://")) {
        ("https", r)
    } else if let Some(r) = url.strip_prefix("http://").or_else(|| url.strip_prefix("HTTP://")) {
        ("http", r)
    } else {
        return Err("Blocked target URL".to_string());
    };
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or("");
    let default_port = if scheme == "https" { 443 } else { 80 };
    let host_port = if authority.starts_with('[') {
        if authority.contains("]:") {
            authority.to_string()
        } else {
            format!("{authority}:{default_port}")
        }
    } else if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{authority}:{default_port}")
    };
    let addrs = host_port
        .to_socket_addrs()
        .map_err(|_| "Upstream DNS resolution failed".to_string())?;
    let mut saw_any = false;
    for addr in addrs {
        saw_any = true;
        if !crate::proxy_http::is_public_ip(addr.ip()) {
            return Err("Blocked target URL (resolved to non-public IP)".to_string());
        }
    }
    if !saw_any {
        return Err("Upstream DNS resolution returned no addresses".to_string());
    }
    Ok(())
}

fn fetch_upstream_via_curl(url: &str) -> Result<(String, Vec<u8>), String> {
    let mut current = url.to_string();
    for _hop in 0..=5 {
        if !is_safe_public_url(&current) {
            return Err("Blocked target URL".to_string());
        }
        verify_host_resolves_public(&current)?;

        let output = Command::new("curl")
            .args([
                "-sS",
                "--proto",
                "=http,https",
                "--max-time",
                "12",
                "--max-filesize",
                "6291456",
                "-A",
                "Mozilla/5.0 (compatible; RustedPS2-Proxy/1.0)",
                "-D",
                "-",
                &current,
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .map_err(|e| format!("failed to run curl: {e}"))?;
        if !output.status.success() {
            return Err("Upstream fetch failed".to_string());
        }
        let raw = output.stdout;
        let mut offset = 0usize;
        let mut status_code = 200u16;
        let mut content_type = "application/octet-stream".to_string();
        let mut location: Option<String> = None;

        while raw[offset..].starts_with(b"HTTP/") {
            let Some(sep) = find_header_end(&raw[offset..]) else {
                break;
            };
            let hdr_str = String::from_utf8_lossy(&raw[offset..offset + sep]);
            if let Some(first) = hdr_str.lines().next() {
                if let Some(code_str) = first.split_whitespace().nth(1) {
                    if let Ok(code) = code_str.parse::<u16>() {
                        status_code = code;
                    }
                }
            }
            location = None;
            for line in hdr_str.lines().skip(1) {
                if let Some((k, v)) = line.split_once(':') {
                    let kt = k.trim();
                    if kt.eq_ignore_ascii_case("content-type") {
                        content_type = v.trim().to_string();
                    } else if kt.eq_ignore_ascii_case("location") {
                        location = Some(v.trim().to_string());
                    }
                }
            }
            offset += sep + 4;
            // Continue only past 1xx interim responses (e.g. 100 Continue).
            if !(100..200).contains(&status_code) {
                break;
            }
        }

        if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
            let Some(loc) = location else {
                return Err("Upstream redirect missing Location header".to_string());
            };
            let Some(next) = resolve_redirect_url(&current, &loc) else {
                return Err("Blocked redirect target URL".to_string());
            };
            if !is_safe_public_url(&next) {
                return Err("Blocked redirect target URL".to_string());
            }
            current = next;
            continue;
        }
        return Ok((content_type, raw[offset..].to_vec()));
    }
    Err("Too many redirects".to_string())
}

fn is_image_payload(ct: &str, body: &[u8]) -> bool {
    ct.to_ascii_lowercase().starts_with("image/")
        || (body.len() >= 12 && &body[0..4] == b"RIFF" && &body[8..12] == b"WEBP")
}

/// Resizes and transcodes any supported image (or WebP/AVIF via `ffmpeg` fallback) into Baseline JPEG.
pub fn transcode_image_to_baseline_jpeg(raw: &[u8], max_dim: u32) -> Option<Vec<u8>> {
    if let Ok(img) = image::load_from_memory(raw) {
        let resized = if img.width() > max_dim || img.height() > max_dim {
            img.resize(max_dim, max_dim, FilterType::Triangle)
        } else {
            img
        };
        let rgb = resized.to_rgb8();
        let mut out = Vec::new();
        let mut enc = JpegEncoder::new_with_quality(Cursor::new(&mut out), 82);
        if enc
            .encode(rgb.as_raw(), rgb.width(), rgb.height(), image::ExtendedColorType::Rgb8)
            .is_ok()
        {
            return Some(out);
        }
    }

    let ffmpeg = find_media_tool("ffmpeg")?;
    let mut child = Command::new(ffmpeg)
        .args([
            "-v",
            "error",
            "-i",
            "pipe:0",
            "-vf",
            &format!("scale='min({max_dim},iw)':'min({max_dim},ih)':force_original_aspect_ratio=decrease"),
            "-frames:v",
            "1",
            "-f",
            "image2",
            "-vcodec",
            "mjpeg",
            "-q:v",
            "5",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // Feed `stdin` on a scoped thread while draining `stdout` concurrently so large images
    // (> OS pipe buffer) can never deadlock between parent write and ffmpeg output write.
    let out = thread::scope(|s| {
        if let Some(mut stdin) = child.stdin.take() {
            s.spawn(move || {
                let _ = stdin.write_all(raw);
            });
        }
        child.wait_with_output().ok()
    })?;
    if out.status.success() && out.stdout.len() >= 3 && out.stdout[0] == 0xFF && out.stdout[1] == 0xD8 {
        Some(out.stdout)
    } else {
        None
    }
}

/// Strips heavy `<script>`, `<style>`, `<svg>`, and HTML comments to shrink pages for the PS2.
pub fn strip_heavy_html_blocks(html: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(html.len().min(262_144));
    let mut i = 0usize;
    while i < html.len() {
        if html[i..].starts_with(b"<!--") {
            if let Some(end) = html[i + 4..].windows(3).position(|w| w == b"-->") {
                i += 4 + end + 3;
                continue;
            }
            break;
        }
        if html[i] == b'<' {
            let mut skipped = false;
            for tag in [b"script".as_slice(), b"style".as_slice(), b"svg".as_slice()] {
                if starts_tag_icase(&html[i + 1..], tag) {
                    if let Some(end) = find_close_tag_icase(&html[i + 1..], tag) {
                        i += 1 + end;
                    } else {
                        i = html.len();
                    }
                    skipped = true;
                    break;
                }
            }
            if skipped {
                continue;
            }
        }
        out.push(html[i]);
        i += 1;
    }
    out
}

fn starts_tag_icase(rest: &[u8], tag: &[u8]) -> bool {
    rest.len() > tag.len()
        && rest[..tag.len()].eq_ignore_ascii_case(tag)
        && matches!(rest[tag.len()], b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/')
}

fn find_close_tag_icase(rest: &[u8], tag: &[u8]) -> Option<usize> {
    let mut i = 0usize;
    while i + 2 + tag.len() < rest.len() {
        if rest[i] == b'<'
            && rest[i + 1] == b'/'
            && rest[i + 2..i + 2 + tag.len()].eq_ignore_ascii_case(tag)
        {
            if let Some(gt) = rest[i + 2 + tag.len()..].iter().position(|&b| b == b'>') {
                return Some(i + 2 + tag.len() + gt + 1);
            }
        }
        i += 1;
    }
    None
}
