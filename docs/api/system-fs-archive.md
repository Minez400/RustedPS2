# System, Files & Archives (`ps2::system`, `ps2::fs`, `ps2::archive`)

`Importable` (`use ps2::system::*;` · `use ps2::fs::*;` · `use ps2::archive::*;`) · Prelude shortcuts: `free_ram_kb`, `free_ram_mb`, `memory_stats`

PlayStation 2 OS subsystems: hardware diagnostics (RAM, R5900 CPU, ROMVER, RTC clock), `.irx` module loading, cooperative EE threads, unified filesystem (`host:`, `cdrom0:`, `mc0:`, `mass:`, `hdd0:`/`pfs0:`), and zero-alloc `.rpak`/`.tar`/`.zip` archive readers with GZIP/Zlib/Deflate decompression.

---

## When to Use

- Query free RAM, BIOS version/region, battery-backed RTC date/time, or return cleanly to OSDSYS.
- Load `.irx` drivers onto the IOP or chain-load another `.elf` (`LoadExecPS2`).
- Read/write files on `host:`, CD/DVD (`cdrom0:`), USB drives (`mass:`), or internal HDD (`hdd0:`/`pfs0:`).
- Stream or decompress assets from `.rpak`, `.tar`, `.zip`, or `gzip`/`zlib` streams without a heap allocator.

---

## Example

```rust
use ps2::system::System;
use ps2::fs::{Fs, MountPoint, OpenFlags, VfsReadSeek};
use ps2::archive::Archive;

// Console diagnostics
let ram_mb = System::ram_mb(); // 32 (retail) or 128 (TOOL)
let now = System::clock();     // Option<Ps2DateTime>

// Safe ISO 9660 path formatting (`cdrom0:\ASSETS\LEVEL1.RPAK;1`)
let mut path_buf = [0u8; 64];
let path = Fs::format_path(MountPoint::Cdrom0, "assets/level1.rpak", &mut path_buf);

// Open RAII file and mount an .rpak Archive
if let Ok(file) = Fs::open(path, OpenFlags::RDONLY) {
    if let Ok(mut pak) = Archive::mount_rpak(file) {
        let mut scratch = [0u8; 4096];
        let mut out = [0u8; 8192];
        let _n = pak.read_auto("map.bin", &mut scratch, &mut out);
    }
}
```

---

## API Reference

### System, Clock, IRX & Boot (`ps2::system::System`)

| Method | Return | Description |
|---|---|---|
| `System::ram_bytes()` / `System::ram_mb()` | `usize` | Detected EE RAM (`32 MB` retail / `128 MB` DevKit TOOL). |
| `System::free_ram_kb()` | `usize` | Free EE RAM in KB (`free_ram_kb()` / `free_ram_mb()` in prelude). |
| `System::uptime_ms()` | `u64` | Monotonic uptime in milliseconds since boot. |
| `System::cpu_info()` / `System::cpu_ticks()` | `EeCpuInfo` / `u32` | R5900 COP0 PRId revision and `COP0 Count` (~294.912 MHz). |
| `System::romver()` | `Result<RomVersion, SifError>` | BIOS version and region (`rom0:ROMVER`: NTSC-U, PAL, NTSC-J). |
| `System::clock()` | `Option<Ps2DateTime>` | Battery-backed RTC (`year, month, day, hour, minute, second`). |
| `System::load_irx(path, args)` | `Result<i32, SifError>` | Loads an `.irx` driver onto the IOP from disk (`host:`, `mc0:`, `cdrom0:`). |
| `System::load_irx_buffer(bytes, args)` | `Result<i32, SifError>` | Loads an `.irx` directly from an embedded `&[u8]` slice. |
| `System::reboot_iop(img_path)` | `Result<(), SifError>` | Reboots the IOP (`None` = clean reset; `Some(path)` = IOPRP/UDNL). |
| `System::load_elf(path)` | `!` | Chain-loads another `.elf` via `LoadExecPS2` (e.g. `"mc0:/BOOT/BOOT.ELF"`). |
| `System::exit_to_browser()` / `System::exit(code)` | `!` | Returns cleanly to OSDSYS (PS2 menu) or exits to loader with status code. |

### EE Threads, Semaphores & Timers (`ps2::system`)

| Type / Function | Description | Quick Example |
|---|---|---|
| `Timer` (`HwTimer`) | Hardware `Timer1` and `Timer2` (never touches BIOS `Timer3`). | `ps2::hw::timer::scope_us(\|\| { ... })` |
| `ThreadHandle` / `ThreadStack` | Native cooperative multithreading on the Emotion Engine. | `System::thread_id()`, `System::yield_thread(p)` |
| `Semaphore` / `Ps2Mutex<T>` | Synchronization primitives across EE threads. | `System::sleep_thread()` |

### Filesystem (`ps2::fs`)

| Prefix | Device | Mount / Requirement |
|---|---|---|
| `host:` | Local PC folder (PCSX2 / PS2Link) | Built-in via `FILEIO` (no extra IRX). |
| `cdrom0:` | CD/DVD or ISO (`cdrom0:\DATA.RPAK;1`) | Built-in or `Fs::mount_cdfs_with`. |
| `mc0:` / `mc1:` | Memory Card slots 1 & 2 | Built-in or via [Memory Card](memory-card.md). |
| `mass:` / `mass0:` | USB FAT32/exFAT drive | `Fs::mount_mass_with(&embed_usb_irx!())`. |
| `hdd0:` / `pfs0:` | PS2 Fat internal APA/PFS HDD | `Fs::mount_hdd_with(&embed_hdd_irx!())` + `Fs::mount_pfs0("hdd0:+PART")`. |

| Function / Type `ps2::fs` | Description | Quick Example |
|---|---|---|
| `Fs::format_path(mount, rel, &mut buf)` | Automatically formats separators and ISO 9660 `;1` suffix. | `Fs::format_path(MountPoint::Cdrom0, "a.bin", &mut b)` |
| `Fs::open(path, flags) -> Result<FileHandle, VfsError>` | Opens an RAII file handle (`VfsReadSeek`; closes on `Drop`). | `Fs::open("host:data.bin", OpenFlags::RDONLY)?` |
| `Fs::stat` / `Fs::mkdir` / `Fs::remove` / `Fs::rmdir` | Queries metadata (`IoStat`) and manages files/directories. | `let st = Fs::stat("host:cfg.bin")?;` |
| `fio_dopen` / `fio_dread` / `fio_dclose` | `FILEIO` directory listing (`fxio_*` / `FxioFileHandle` for HDD). | `let fd = fio_dopen("mass:/");` |
| `RpakStreamIndex` / `AsyncLoader` | Sector streaming for large `.rpak` packs and cooperative non-blocking loading. | `RpakStreamIndex::open(...)` |

### Archives & Compression (`ps2::archive`)

| Function / Type | Description | Quick Example |
|---|---|---|
| `Archive::mount_rpak(reader)` / `mount_tar(reader)` / `mount_zip(reader, size)` | Mounts `.rpak`, `.tar`, or `.zip` (Store/Deflate) over any `VfsReadSeek`. | `let mut z = Archive::mount_zip(f, len)?;` |
| `archive.read_auto(path, &mut scratch, &mut out)` | Reads and decompresses an entry by relative path. | `z.read_auto("lvl/map.bin", &mut tmp, &mut out)?` |
| `TarReader::open` / `ZipStoreReader::open` | Direct indexed access (`.find(path)`). | `tar.find("readme.txt")` |
| `inflate_gzip` / `inflate_zlib` / `inflate_raw` | Pure `#![no_std]` RFC 1951/1952/1950 decompression. | `inflate_gzip(&src, &mut dst)?` |

---

> **See also:** [Memory Card & Saves](memory-card.md) · [Networking & TLS](network-and-tls.md) · [Particles, Video & HW](particles-video-debug-hw.md) · [API Index](README.md)
