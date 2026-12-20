# 🌐 Rede, HTTP/HTTPS (TLS 1.3), JSON & HTML (`ps2::net` & `ps2-tls`)

`📥 Importável` (`use ps2::net::*;`) · TLS bruto: `use ps2::raw::tls::*;` · HTML: `use ps2::raw::engine::html::*;`

Pilha de rede completa para PlayStation 2: DHCP não-bloqueante, cache DNS LRU, sockets TCP/UDP com chunking anti-`DMAC BUSERR`, cliente **HTTP/1.1 + HTTPS nativo com TLS 1.3 (RFC 8446)** em Rust puro (`X25519` + `ChaCha20-Poly1305` + `AES-128-GCM`), cookies, descompressão GZIP automática, parser JSON zero-alloc e motor HTML-lite com imagens inline.

---

## 💡 Quando Usar

- Consumir APIs REST modernas (`https://`) no PS2 com JSON zero-alloc.
- Criar jogos multiplayer em LAN/Internet usando `TcpSocket` ou `UdpSocket`.
- Construir navegadores, clientes RSS, placares online ou ferramentas de telemetria.

---

## 🎯 Exemplo de Uso

```rust
use ps2::prelude::*;
use ps2::net::{Http, NetIrxBundle, ip_config, json, start_with_bundle};

// Embute ps2dev9, netman, smap, ps2ip(-nm) e ps2ips da pasta `irx/`
static NET_IRX: NetIrxBundle<'static> = embed_net_irx!("irx");
static mut NET_BUF: [u8; 256 * 1024] = [0; 256 * 1024];

// Inicialização não-bloqueante (mantém a UI a 60 FPS durante o DHCP)
let _ = start_with_bundle(&NET_IRX);

if let Some(cfg) = ip_config() {
    if cfg.ip.0 != [0, 0, 0, 0] {
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(NET_BUF) };
        if let Ok(res) = Http::get("https://api.exemplo.com/status", buf) {
            if let Ok(text) = core::str::from_utf8(res.body) {
                let players = json::get_i64(text, "players").unwrap_or(0);
                let _ = players;
            }
        }
    }
}
```

> **PCSX2:** Ative a rede em **Configurações → Rede e HDD → Ethernet → Tipo de Dispositivo: `Sockets`** (fornece DHCP/NAT automático via rede do PC).

---

## 📖 Referência da API

### Inicialização, DHCP & DNS (`ps2::net`)

| Função / Macro | Descrição | Exemplo Rápido |
|---|---|---|
| `embed_net_irx!("irx")` / `embed_native_net_irx!("irx")` | Embute os drivers IRX de rede no ELF em tempo de compilação. | `static NET: NetIrxBundle = embed_net_irx!("irx");` |
| `start_with_bundle(&bundle)` | **Não-bloqueante:** carrega IRXs e inicia DHCP em background. | `start_with_bundle(&NET)?;` |
| `init_with_bundle(&bundle)` | Carrega IRXs, sobe `sm0` e bloqueia até 4,5 s esperando IPv4. | `init_with_bundle(&NET)?;` |
| `wait_dhcp(timeout_ms)` / `ip_config() -> Option<IpConfig>` | Aguarda IPv4 ou consulta IP, máscara, gateway e MAC da interface `sm0`. | `let cfg = ip_config();` |
| `resolve(host)` / `resolve_cached(host)` | Resolução DNS UDP (`1.1.1.1`/`8.8.8.8`); `resolve_cached` usa cache LRU de 32 entradas com TTL. | `let ip = resolve_cached("example.com")?;` |
| `DnsCache<N>` | Estrutura reutilizável para caches DNS customizados. | `DnsCache::<32>::new()` |

### Cliente HTTP/1.1 + HTTPS TLS 1.3 (`Http`)

| Método / Função | Descrição | Exemplo Rápido |
|---|---|---|
| `Http::get(url, &mut buf) -> Result<HttpResult, HttpError>` | `GET` HTTP/HTTPS com redirecionamento (até 5 hops), chunked e GZIP automáticos. | `Http::get("https://...", buf)?` |
| `Http::get_truncated(url, &mut buf)` | Trunca graciosamente se o corpo exceder `buf` retornando `(HttpResult, was_truncated)`. | `let (r, trunc) = Http::get_truncated(u, buf)?;` |
| `Http::post(url, body, &mut buf)` | Envia requisição `POST` com `Content-Length` automático. | `Http::post(u, b"{\"ok\":true}", buf)?` |
| `Http::request(method, url, body, &mut buf)` | Requisição genérica (`HttpMethod::Get`, `Post`, `Head`). | `Http::request(HttpMethod::Head, u, &[], buf)?` |
| `set_tls_verify_mode(mode)` / `tls_verify_mode()` | `TlsVerifyMode::RequireHostname` (padrão, valida X.509 CN/SAN) ou `SkipVerification`. | `set_tls_verify_mode(TlsVerifyMode::RequireHostname);` |
| `clear_http_caches()` | Limpa cache DNS em RAM e todos os cookies de sessão (`CookieJar`). | `clear_http_caches();` |
| `HttpResult` | Campos: `status`, `content_type`, `body` (já descomprimido), `is_https`, `final_url_str()`. | `let url = res.final_url_str();` |

### Sockets TCP/UDP & TLS 1.3 Direto

| Tipo / Método | Descrição | Exemplo Rápido |
|---|---|---|
| `TcpSocket::connect(addr)` | Conecta via TCP (RAII fecha no `Drop`); métodos `send`, `recv_timeout(buf, ms)`. | `let mut s = TcpSocket::connect(addr)?;` |
| `UdpSocket::bind(addr)` | Abre datagrama UDP (`send_to`, `recv_timeout(buf, ms)`). | `let mut u = UdpSocket::bind(addr)?;` |
| `TlsStream::connect(tcp, cfg, &mut rng, &mut static_bufs)` | Envolve `TcpSocket` em TLS 1.3 (`write_all`, `read`, `close_notify`; `TlsBuffers` ~36 KB deve ser `static`). | `TlsStream::connect(s, cfg, &mut rng, bufs)?` |

### JSON Zero-Alloc (`ps2::net::json`) & HTML-Lite (`HtmlDocument`)

| Função / Tipo | Descrição | Exemplo Rápido |
|---|---|---|
| `json::get_raw(s, key) -> Option<&str>` | Extrai fatia bruta (objeto `{...}`, array `[...]`, número ou string). | `json::get_raw(body, "meta")` |
| `json::get_str(s, key)` / `get_i64(s, key)` / `get_bool(s, key)` | Extrai string sem aspas, inteiro `i64` ou booleano sem alocação. | `json::get_str(body, "title")` |
| `HtmlDocument<MAX_LINES, MAX_LINKS>` | Parser HTML-lite com word-wrap, entidades HTML, links (`<a>`) e imagens inline (`<img>` + `set_image_row_span`, `init_single_image`). | `doc.set_image_row_span(0, 8);` |

> **Atenção à Stack do EE:** Buffers de resposta HTTP (`256 KB`–`1 MB`) e `TlsBuffers` (~36 KB) devem ficar em `static` — nunca como variáveis locais na stack!

---

> 🔗 **Veja também:** [Sistema & Archives (`inflate_gzip`)](system-fs-archive.md) · [Desenho 2D (`decode_image`)](draw-2d.md) · [Índice da API](README.md)
