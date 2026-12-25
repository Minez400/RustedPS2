# Networking, HTTP/HTTPS (TLS 1.3), JSON & HTML (`ps2::net` & `ps2-tls`)

`Importable` (`use ps2::net::*;`) · Raw TLS: `use ps2::raw::tls::*;` · HTML: `use ps2::raw::engine::html::*;`

Complete PlayStation 2 networking stack: non-blocking DHCP, LRU DNS cache, TCP/UDP sockets with anti-`DMAC BUSERR` chunking, **HTTP/1.1 + native TLS 1.3 (RFC 8446) HTTPS client** in pure Rust (`X25519` + `ChaCha20-Poly1305` + `AES-128-GCM`), cookies, automatic GZIP decompression, zero-alloc JSON parser, and HTML-lite layout engine with inline images.

---

## When to Use

- Consume modern REST APIs (`https://`) on PS2 with zero-alloc JSON.
- Build LAN/Internet multiplayer games using `TcpSocket` or `UdpSocket`.
- Build web browsers, RSS readers, online leaderboards, or telemetry clients.

---

## Example

```rust
use ps2::prelude::*;
use ps2::net::{Http, NetIrxBundle, ip_config, json, start_with_bundle};

// Embeds ps2dev9, netman, smap, ps2ip(-nm), and ps2ips from `irx/`
static NET_IRX: NetIrxBundle<'static> = embed_net_irx!("irx");
static mut NET_BUF: [u8; 256 * 1024] = [0; 256 * 1024];

// Non-blocking init (keeps UI at 60 FPS during DHCP)
let _ = start_with_bundle(&NET_IRX);

if let Some(cfg) = ip_config() {
    if cfg.ip.0 != [0, 0, 0, 0] {
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(NET_BUF) };
        if let Ok(res) = Http::get("https://api.example.com/status", buf) {
            if let Ok(text) = core::str::from_utf8(res.body) {
                let players = json::get_i64(text, "players").unwrap_or(0);
                let _ = players;
            }
        }
    }
}
```

> **PCSX2:** Enable networking in **Settings → Network & HDD → Ethernet → Device Type: `Sockets`** (provides automatic DHCP/NAT via your PC).

---

## API Reference

### Init, DHCP & DNS (`ps2::net`)

| Function / Macro | Description | Quick Example |
|---|---|---|
| `embed_net_irx!("irx")` / `embed_native_net_irx!("irx")` | Embeds network IRX drivers into the ELF at compile time. | `static NET: NetIrxBundle = embed_net_irx!("irx");` |
| `start_with_bundle(&bundle)` | **Non-blocking:** loads IRXs and kicks off DHCP in the background. | `start_with_bundle(&NET)?;` |
| `init_with_bundle(&bundle)` | Loads IRXs, brings up `sm0`, and blocks up to 4.5s for IPv4. | `init_with_bundle(&NET)?;` |
| `wait_dhcp(timeout_ms)` / `ip_config() -> Option<IpConfig>` | Waits for IPv4 or queries IP, netmask, gateway, and MAC on `sm0`. | `let cfg = ip_config();` |
| `resolve(host)` / `resolve_cached(host)` | UDP DNS resolution (`1.1.1.1`/`8.8.8.8`); `resolve_cached` uses a 32-entry TTL LRU cache. | `let ip = resolve_cached("example.com")?;` |
| `DnsCache<N>` | Reusable custom-sized DNS cache. | `DnsCache::<32>::new()` |

### HTTP/1.1 + HTTPS TLS 1.3 Client (`Http`)

| Method / Function | Description | Quick Example |
|---|---|---|
| `Http::get(url, &mut buf) -> Result<HttpResult, HttpError>` | HTTP/HTTPS `GET` with redirects (up to 5 hops), chunked transfer, and auto-GZIP. | `Http::get("https://...", buf)?` |
| `Http::get_truncated(url, &mut buf)` | Truncates gracefully if body exceeds `buf`, returning `(HttpResult, was_truncated)`. | `let (r, trunc) = Http::get_truncated(u, buf)?;` |
| `Http::post(url, body, &mut buf)` | Sends a `POST` request with automatic `Content-Length`. | `Http::post(u, b"{\"ok\":true}", buf)?` |
| `Http::request(method, url, body, &mut buf)` | Generic request (`HttpMethod::Get`, `Post`, `Head`). | `Http::request(HttpMethod::Head, u, &[], buf)?` |
| `set_tls_verify_mode(mode)` / `tls_verify_mode()` | `TlsVerifyMode::RequireHostname` (default, validates X.509 CN/SAN) or `SkipVerification`. | `set_tls_verify_mode(TlsVerifyMode::RequireHostname);` |
| `clear_http_caches()` | Clears in-RAM DNS cache and session cookies (`CookieJar`). | `clear_http_caches();` |
| `HttpResult` | Fields: `status`, `content_type`, `body` (decompressed), `is_https`, `final_url_str()`. | `let url = res.final_url_str();` |

### TCP/UDP Sockets & Direct TLS 1.3

| Type / Method | Description | Quick Example |
|---|---|---|
| `TcpSocket::connect(addr)` | Connects via TCP (RAII close on `Drop`); `send`, `recv_timeout(buf, ms)`. | `let mut s = TcpSocket::connect(addr)?;` |
| `UdpSocket::bind(addr)` | Opens a UDP datagram socket (`send_to`, `recv_timeout(buf, ms)`). | `let mut u = UdpSocket::bind(addr)?;` |
| `TlsStream::connect(tcp, cfg, &mut rng, &mut static_bufs)` | Wraps `TcpSocket` in TLS 1.3 (`write_all`, `read`, `close_notify`; `TlsBuffers` ~36 KB must be `static`). | `TlsStream::connect(s, cfg, &mut rng, bufs)?` |

### Zero-Alloc JSON (`ps2::net::json`) & HTML-Lite (`HtmlDocument`)

| Function / Type | Description | Quick Example |
|---|---|---|
| `json::get_raw(s, key) -> Option<&str>` | Extracts raw slice (object `{...}`, array `[...]`, number, or string). | `json::get_raw(body, "meta")` |
| `json::get_str(s, key)` / `get_i64(s, key)` / `get_bool(s, key)` | Extracts unquoted string, `i64`, or bool with zero heap allocation. | `json::get_str(body, "title")` |
| `HtmlDocument<MAX_LINES, MAX_LINKS>` | HTML-lite parser with word-wrap, entities, links (`<a>`), and inline images (`<img>`). | `doc.set_image_row_span(0, 8);` |

> **EE Stack Warning:** HTTP response buffers (`256 KB`–`1 MB`) and `TlsBuffers` (~36 KB) must live in `static` memory — never as stack locals!

---

> **See also:** [System & Archives (`inflate_gzip`)](system-fs-archive.md) · [2D Drawing (`decode_image`)](draw-2d.md) · [API Index](README.md)
