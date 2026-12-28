# Saves, Files, System & HTTPS Networking

> **Imports:** `SaveSlot` is in `ps2::prelude::*`. Use `ps2::fs`, `ps2::archive`, `ps2::system`, and `ps2::net` for storage, OS, and networking.

---

## 1. Memory Card Saves (`SaveSlot`)

`SaveSlot` automatically creates `icon.sys`, a 3D `.ico` icon (default colored cube or custom `.ico`), and CRC32-verified saves, falling back through `mc0:` → `mc1:` → `host:`.

```rust
use ps2::prelude::*;

static MY_ICON: &[u8] = include_bytes!("my_game.ico");

let slot = SaveSlot::new("BASCUS-99100GAME")
    .title("My PS2 Game", "Progress")
    .icon_color([72, 204, 255, 255])
    .icon_bytes(MY_ICON); // optional: omit to auto-generate a 3D cube

// Save schema v1
let _ = slot.save(1, &highscore.to_le_bytes());

// Load any valid version (great for save migrations)
let mut buf = [0u8; 32];
if let Ok((version, len, _backend)) = slot.load_any(&mut buf) {
    if version >= 1 && len >= 4 {
        highscore = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    }
}
```

| Function / Type | What it does |
|---|---|
| `SaveSlot::new(id).title(l1, l2).icon_color(rgba).icon_bytes(ico)` | Configures a Memory Card save slot |
| `.save(ver, data)` / `.load(ver, &mut buf)` / `.load_any(&mut buf)` | CRC32-checked save & load across `Mc0`, `Mc1`, `Host` |
| `probe_mc_port(McPort::SLOT0)` | Detects card type, format status, and free clusters |
| `McPort` / `McIconSys` / `write_cube_icon` / `write_static_icon` | Low-level Memory Card & 3D `.ico` helpers (`ps2::mc`) |

---

## 2. Filesystem, Archives & System (`ps2::fs`, `ps2::archive`, `ps2::system`)

Supported mount prefixes: `host:` (PCSX2/PS2Link), `cdrom0:` (ISO/DVD), `mc0:`/`mc1:`, `mass:` (USB via `Fs::mount_mass_with(&embed_usb_irx!())`), and `hdd0:`/`pfs0:` (HDD via `Fs::mount_hdd_with(&embed_hdd_irx!())`).

```rust
use ps2::fs::{Fs, MountPoint, OpenFlags, VfsReadSeek};
use ps2::archive::Archive;
use ps2::system::System;

// Console info & RTC clock
let ram_mb = System::ram_mb(); // 32 (retail) or 128 (TOOL)
let now = System::clock();     // Option<Ps2DateTime>

// ISO 9660 path formatting (`cdrom0:\ASSETS\LEVEL1.RPAK;1`)
let mut pbuf = [0u8; 64];
let path = Fs::format_path(MountPoint::Cdrom0, "assets/level1.rpak", &mut pbuf);

if let Ok(file) = Fs::open(path, OpenFlags::RDONLY) {
    if let Ok(mut pak) = Archive::mount_rpak(file) {
        let mut scratch = [0u8; 4096];
        let mut out = [0u8; 8192];
        let _n = pak.read_auto("map.bin", &mut scratch, &mut out);
    }
}
```

| Function / Type | What it does |
|---|---|
| `Fs::open(path, OpenFlags)` | Opens an RAII `FileHandle` (`read`, `write`, `seek`; closes on `Drop`) |
| `Fs::stat` / `mkdir` / `remove` / `fio_dopen` / `fio_dread` | File metadata, directory creation, and directory listing |
| `Archive::mount_rpak` / `mount_tar` / `mount_zip` | Zero-alloc archive readers over any `VfsReadSeek` |
| `inflate_gzip` / `inflate_zlib` / `inflate_raw` | Pure `#![no_std]` decompression (`ps2::archive`) |
| `System::uptime_ms()` / `clock()` / `romver()` / `ram_mb()` | Hardware clock, BIOS region/version, and RAM size |
| `System::load_irx_buffer` / `load_elf` / `exit_to_browser()` | Load IRX drivers, chain-load ELFs, or return to PS2 OSDSYS |

---

## 3. Native Networking & HTTPS TLS 1.3 (`ps2::net`)

> **PCSX2:** Enable networking in **Settings → Network & HDD → Ethernet → Device Type: `Sockets`**.
> **Stack rule:** Always keep HTTP buffers (`256 KB`–`1 MB`) in `static` / `StaticSlot`, never on `main()`'s stack!

```rust
use ps2::net::{Http, NetIrxBundle, ip_config, json, start_with_bundle};
use ps2::prelude::*;

static NET_IRX: NetIrxBundle<'static> = embed_net_irx!("irx");
static HTTP_BUF: StaticSlot<[u8; 256 * 1024]> = StaticSlot::new([0; 256 * 1024]);

// Non-blocking DHCP (keeps UI at 60 FPS)
let _ = start_with_bundle(&NET_IRX);

if let Some(buf) = HTTP_BUF.take() {
    if ip_config().is_some_and(|c| c.ip.0 != [0, 0, 0, 0]) {
        if let Ok(res) = Http::get("https://api.example.com/status", buf) {
            if let Ok(text) = core::str::from_utf8(res.body) {
                let _players = json::get_i64(text, "players").unwrap_or(0);
            }
        }
    }
}
```

| Function / Type | What it does |
|---|---|
| `embed_net_irx!("irx")` / `embed_native_net_irx!("irx")` | Embeds network IRX drivers into the ELF at compile time |
| `start_with_bundle(&net)` / `ip_config()` / `resolve_cached(host)` | Non-blocking DHCP, interface IP/MAC, and 32-entry LRU DNS cache |
| `Http::get` / `get_truncated` / `post` / `request` | HTTP/1.1 + native TLS 1.3 HTTPS with redirects, chunked, cookies, and GZIP |
| `TcpSocket::connect(addr)` / `UdpSocket::bind(addr)` | RAII TCP/UDP sockets with anti-`BUSERR` chunking |
| `json::get_str` / `get_i64` / `get_bool` / `get_raw` | Zero-allocation JSON field extraction |
| `HtmlDocument<LINES, LINKS>` | HTML-lite parser with links and inline `PNG`/`JPEG` images |

---

**Next →** **[Debug, Particles & Hardware](debug-and-hardware.md)** · **Prev ←** **[Audio & Video](audio-and-video.md)** · **[Docs Index](README.md)**
