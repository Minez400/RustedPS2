<div align="center">

<img src="logos/rustedps2_title.jpg" alt="RustedPS2 Logo" width="260" />

<h1>RustedPS2</h1>

<p><strong>A pure-Rust (<code>#![no_std]</code>) SDK, game engine, native IOP IRX driver suite, and TLS 1.3 networking stack for the PlayStation 2.</strong></p>

<p>
  <a href="https://github.com/Minez400/RustedPS2/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Minez400/RustedPS2/ci.yml?branch=main&label=CI&style=flat-square" alt="CI Status" /></a>
  <a href="https://github.com/Minez400/RustedPS2/releases"><img src="https://img.shields.io/github/v/release/Minez400/RustedPS2?include_prereleases&style=flat-square&color=E86A24" alt="Latest Release" /></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat-square" alt="License: MIT OR Apache-2.0" /></a>
  <img src="https://img.shields.io/badge/Rust-no__std-orange?style=flat-square&logo=rust" alt="Rust no_std" />
  <img src="https://img.shields.io/badge/target-MIPS%20R5900%20%2F%20R3000A-4B5563?style=flat-square" alt="Target MIPS R5900 / R3000A" />
  <img src="https://img.shields.io/badge/examples-13%20ready-10B981?style=flat-square" alt="13 Ready Examples" />
</p>

<p>
  <a href="#quick-start">Quick Start</a> •
  <a href="#features">Features</a> •
  <a href="examples/README.md">Examples</a> •
  <a href="docs/README.md">Documentation (PT-BR)</a> •
  <a href="docs/api/README.md">API Reference</a> •
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

</div>

---

## Overview

**RustedPS2** removes the friction of classic PlayStation 2 homebrew development by providing a modular, zero-allocation bare-metal Rust SDK targeting the **Emotion Engine (MIPS R5900)**, **VU0/VU1**, **Graphics Synthesizer (GS)**, **SPU2**, and **IOP (MIPS R3000A)** — with no C/GCC runtime dependency.

> **Note:** Detailed technical guides under [`docs/`](docs/README.md) are currently written in Portuguese (PT-BR). English translations are welcome!

## Features

- **2D & 3D Engine (GS + VU1):** Batched 2D primitives (`Draw::batch`), `Sprite`, `TileMap`, offscreen `RenderTarget`, UTF-8 fonts (`.ps2font`), 22 video modes (`240p`–`1080i` / `XGA`), GS Fog, 4 dynamic lights (`LightSlot`/`LightSystem`), `FollowCamera`, AABB physics, and a VU1 assembler (`VuProgramBuilder`).
- **Real R5900 & IOP Performance:** Hardware COP1 math in `ps2-vu` (`sqrt.s`/`abs.s`/`rsqrt`), double-buffered asynchronous UCAB GIF DMA, cached `model_mat` transforms in `World<128>`, persistent SIFRPC semaphore, and **7 native Rust IOP drivers** (`iop/rps2-*`).
- **Real Audio (SPU2) & Video (MJPEG / IPU):** Zero-alloc PCM synthesizer (`Synth`), `.vag` ADPCM sound effects (`Sfx`), background streaming for `.wav`, `.ads`, and `.vag` via `Music` over `rps2-audio.irx` AutoDMA, plus `.ps2vid`/`.avi` MJPEG demuxing and `rps2 cook-video` (`ffmpeg` transcoding).
- **Storage, Input & Native HTTPS (TLS 1.3):** DualShock 2 (analog, pressure `0..=255`, rumble, Multitap), USB keyboard/mouse, Memory Card (`mc0:`/`mc1:` with CRC32 saves & 3D `.ico` icons), USB Mass (`mass:`), HDD (`hdd0:`/`pfs0:`), CD/DVD (`cdrom0:`), pure-Rust TCP/IP stack (`ps2-net`), **TLS 1.3 HTTPS client (`ps2-tls`)**, and runtime `PNG`/`JPEG`/`BMP`/`TGA` decoding.

## Quick Example

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(resolution = "640x448p", depth = 16, clear_color = 0x0A1228, debug_toggle = "select")]
fn main() {
    let cube = Entity::cube([0.0, 0.25, 0.0], 1.2)
        .tint(rgb(220, 235, 255))
        .spawn();
    let mut yaw = 0.45f32;
    let mut pitch = 0.28f32;

    while next_frame() {
        let dt = dt();
        let mv = pad(0).move_axis();
        yaw -= mv[0] * 1.4 * dt;
        pitch = (pitch - mv[1] * 1.1 * dt).clamp(-1.2, 1.2);
        cube.update(|e| {
            e.rotate(0.0, 0.7 * dt, 0.0);
        });
        set_camera_orbit([0.0, 0.0, 0.0], yaw, pitch, 5.5);

        draw_scene();
        let (_, sh) = screen_size();
        text!(
            16,
            sh.saturating_sub(24),
            CYAN,
            "{} | {:.1} FPS | RAM: {} KB | VRAM: {} KB",
            resolution_name(),
            fps(),
            free_ram_kb(),
            free_vram_kb()
        );
    }
}
```

## Workspace Structure

- [`crates/`](crates/) — 17 modular Rust crates:
  - Core SDK: `ps2` (single-import `use ps2::prelude::*;`), `ps2-macros`, `ps2-engine`, `ps2-gs`, `ps2-vu`, `ps2-dma`, `ps2-hal`, `ps2-io`
  - Networking & IOP: `ps2-net` (`#![no_std]` TCP/IP), `ps2-tls` (`#![no_std]` RFC 8446 TLS 1.3), `ps2-iop`, `ps2-irx`
  - Tooling: `ps2-formats`, `ps2-cooker`, `ps2-elf-check`, `ps2-debug-bridge`, `ps2-cli` (`rps2`)
- [`iop/`](iop/) — 7 native Rust IOP IRX drivers (`rps2-core`, `rps2-dev9`, `rps2-smap`, `rps2-ata`, `rps2-usb`, `rps2-audio`, `rps2-ips`).
- [`examples/`](examples/README.md) — 13 complete projects ready to run on PCSX2 or real PS2 hardware.
- [`docs/`](docs/README.md) — Official documentation, 16-module API reference, architecture guide, and progressive cookbook (PT-BR).
- [`toolchains/`](toolchains/) — Target JSON specs (EE R5900 & IOP R3000A), linker scripts, and bundled IRXs.

## Quick Start

### 1. Install the `rps2` CLI (or download a prebuilt binary from [Releases](https://github.com/Minez400/RustedPS2/releases))

```powershell
cargo install --path crates/ps2-cli --force
rps2 doctor
```

### 2. Create and run a new project

```powershell
# Available templates: 3d, 2d, app
rps2 new my-game -t 3d
cd my-game
rps2 dev
```

### 3. Build and run included examples

```powershell
# Compile and launch directly in PCSX2
rps2 run examples/cube-jumper --release
rps2 run examples/dino-runner --release
rps2 run examples/ps2-browser --release
rps2 run examples/ps2-media-player --release

# Build a bootable ISO for PCSX2 or real hardware
rps2 iso examples/cube-jumper --release
```

## Verification

Run the full SDK verification suite (`clippy -D warnings`, workspace tests, and MIPS `--release` builds checked by `ps2-elf-check`):

```powershell
rps2 verify
```

## Contributing & Changelog

- Read [CONTRIBUTING.md](CONTRIBUTING.md) and [CONSTRAINTS.md](CONSTRAINTS.md) before opening a Pull Request.
- Release notes are tracked in [CHANGELOG.md](CHANGELOG.md).

## License

Dual-licensed under **[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)**.
Prebuilt `.irx` modules under `toolchains/irx/` are redistributed from `ps2dev/ps2sdk` under **AFL-2.0** (see [toolchains/irx/README.md](toolchains/irx/README.md)).
