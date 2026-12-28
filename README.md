<div align="center">

<img src="logos/rustedps2_title.svg" alt="RustedPS2" width="220" />

<p><strong>Pure-Rust (<code>#![no_std]</code>) SDK, 2D/3D game engine, native IOP drivers, and TLS 1.3 stack for the PlayStation 2.</strong></p>

<p>
  <a href="https://github.com/Minez400/RustedPS2/releases"><img src="https://img.shields.io/github/v/release/Minez400/RustedPS2?include_prereleases&style=flat-square&color=E85A1E" alt="Release" /></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-2563EB?style=flat-square" alt="License" /></a>
  <img src="https://img.shields.io/badge/Rust-no__std-D9531E?style=flat-square&logo=rust&logoColor=white" alt="Rust no_std" />
  <img src="https://img.shields.io/badge/target-MIPS%20R5900%20%2F%20R3000A-374151?style=flat-square" alt="MIPS R5900 / R3000A" />
</p>

<p>
  <a href="#quick-start">Quick Start</a> •
  <a href="#highlights">Highlights</a> •
  <a href="#examples">Examples</a> •
  <a href="docs/README.md">Documentation</a> •
  <a href="docs/getting-started.md">Getting Started</a>
</p>

</div>

---

**RustedPS2** lets you build PlayStation 2 games, apps, and network tools in modern bare-metal Rust (`#![no_std]`) targeting the **Emotion Engine (R5900)**, **VU0/VU1**, **Graphics Synthesizer (GS)**, **SPU2**, and **IOP (R3000A)** — with a single dependency (`use ps2::prelude::*;`) and zero C/GCC runtime.

## Highlights

| Subsystem | Capabilities |
|---|---|
| **2D & 3D Engine** | Batched 2D (`Draw::batch`), `Sprite`, `TileMap`, `RenderTarget`, `.ps2font` UTF-8 fonts, 22 video modes (`240p`–`1080i`), GS Fog, 4 dynamic lights, planar shadows, `FollowCamera`, AABB physics, and VU1 assembler (`VuProgramBuilder`). |
| **Audio & Video** | Built-in zero-alloc PCM synth (`Synth`), `.vag` ADPCM SFX (`Sfx`), background streaming for `.wav`/`.ads`/`.vag` (`Music`) via SPU2 AutoDMA, plus `.ps2vid`/`.avi` MJPEG+PCM playback and `rps2 cook-video`. |
| **Native IOP Drivers** | 7 pure-Rust MIPS-I `.irx` drivers (`rps2-core`, `rps2-dev9`, `rps2-smap`, `rps2-ata`, `rps2-usb`, `rps2-audio`, `rps2-ips`) plus `rps2 build-irx` / `check-irx`. |
| **Networking & TLS 1.3** | Pure-Rust `#![no_std]` TCP/IP (`ps2-net`), RFC 8446 **HTTPS TLS 1.3** (`ps2-tls`), DNS cache, cookies, GZIP, zero-alloc JSON, HTML-lite, and runtime `PNG`/`JPEG`/`BMP`/`TGA` decoding. |
| **Input & Storage** | DualShock 2 (analog, `0..=255` pressure, rumble, Multitap), USB keyboard/mouse, Memory Card (`SaveSlot` with CRC32 + 3D `.ico`), USB (`mass:`), HDD (`hdd0:`/`pfs0:`), and CD/DVD (`cdrom0:`). |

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
    let (mut yaw, mut pitch) = (0.45f32, 0.28f32);

    while next_frame() {
        let mv = pad(0).move_axis();
        yaw -= mv[0] * 1.4 * dt();
        pitch = (pitch - mv[1] * 1.1 * dt()).clamp(-1.2, 1.2);

        cube.update(|e| { e.rotate(0.0, 0.7 * dt(), 0.0); });
        set_camera_orbit([0.0, 0.0, 0.0], yaw, pitch, 5.5);

        draw_scene();
        let (_, sh) = screen_size();
        text!(16, sh - 24, CYAN, "{} | {:.1} FPS | VRAM: {} KB", resolution_name(), fps(), free_vram_kb());
    }
}
```

## Quick Start

**1. Install `rps2`** *(or grab a prebuilt binary from [Releases](https://github.com/Minez400/RustedPS2/releases))*

```powershell
rustup toolchain install nightly
rustup component add rust-src --toolchain nightly
cargo install --path crates/ps2-cli --force
rps2 doctor
```

**2. Create & run a project**

```powershell
rps2 new my-game -t 3d   # templates: 3d, 2d, app
cd my-game
rps2 dev                 # cooks assets, builds MIPS ELF, launches PCSX2
```

**3. Run included examples or build an ISO**

```powershell
rps2 run examples/cube-jumper --release
rps2 iso examples/cube-jumper --release
```

## Examples

13 complete PS2 projects are included in [`examples/`](examples/README.md):

| Example | What it showcases |
|---|---|
| **[cube-jumper](examples/cube-jumper/)** | 3-stage 3D platformer with `PSMT8` textures, 3D checkpoint totems, GS Fog, `Synth`, and Memory Card 3D `.ico`. |
| **[dino-runner](examples/dino-runner/)** | 2D Chrome Dino runner with GS Day/Night inversion, 7 Moon phases, SPU2 sound, and voxel T-Rex MC icon. |
| **[ps2-browser](examples/ps2-browser/)** | Native PS2 web browser with HTTPS TLS 1.3, HTML-lite, cookies, tabs, and inline `PNG`/`JPEG` images. |
| **[ps2-chat](examples/ps2-chat/)** | E2EE TCP chat (`ChaCha20-Poly1305` + Ed25519), bottom-docked 4-layer OSK, and configurable Python server. |
| **[ps2-media-player](examples/ps2-media-player/)** | `.wav`/`.ads`/`.vag` SPU2 audio player and `.ps2vid`/`.avi` MJPEG + synced PCM video player. |

See all 13 projects in **[examples/README.md](examples/README.md)**.

## Workspace Layout

| Folder | Contents |
|---|---|
| [`crates/`](crates/) | 17 modular Rust crates (`ps2`, `ps2-engine`, `ps2-gs`, `ps2-vu`, `ps2-io`, `ps2-net`, `ps2-tls`, `ps2-cli`, etc.) |
| [`iop/`](iop/) | 7 native Rust MIPS-I IOP `.irx` drivers |
| [`examples/`](examples/README.md) | 13 ready-to-run PlayStation 2 examples |
| [`docs/`](docs/README.md) | Modular guides covering setup, input, 2D, 3D, audio/video, saves, networking, and hardware |
| [`toolchains/`](toolchains/) | EE R5900 & IOP R3000A target specs, linker scripts, and bundled IRXs |

<details>
<summary>Full crate &amp; driver list</summary>

- **Core SDK:** `ps2`, `ps2-macros`, `ps2-engine`, `ps2-gs`, `ps2-vu`, `ps2-dma`, `ps2-hal`, `ps2-io`, `ps2-formats`
- **Networking & IOP:** `ps2-net`, `ps2-tls`, `ps2-iop`, `ps2-irx`
- **Tooling:** `ps2-cooker`, `ps2-elf-check`, `ps2-debug-bridge`, `ps2-cli` (`rps2`)
- **Native IRXs (`iop/`):** `rps2-core`, `rps2-dev9`, `rps2-smap`, `rps2-ata`, `rps2-usb`, `rps2-audio`, `rps2-ips`

</details>

## Documentation & Verification

- **[Documentation Index](docs/README.md)** — Modular topic guides (setup, input/UI, 2D/sprites, 3D/physics, audio/video, saves/HTTPS, and hardware).
- **[Getting Started](docs/getting-started.md)** — Toolchain setup, `rps2` CLI commands, and `#[ps2::main]` options.
- Run `rps2 verify` to execute `clippy -D warnings`, workspace tests, and MIPS `--release` checks across all 13 examples.

## Contributing & License

- Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) and [CHANGELOG.md](CHANGELOG.md).
- Dual-licensed under **[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)**. Prebuilt `.irx` modules under `toolchains/irx/` are redistributed from `ps2dev/ps2sdk` under **AFL-2.0** ([details](toolchains/irx/README.md)).
