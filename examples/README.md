# Examples — RustedPS2 SDK

All **13 projects** in `examples/` are written in pure `#![no_std]` Rust targeting MIPS R5900 (`mipsel-sony-ps2-llvm`) and validated with `ps2-elf-check` via `rps2 verify`.

Build and launch any example directly in PCSX2 from the repository root:

```powershell
rps2 run examples/<name> --release
```

---

## Games

| Example | Description | Highlights |
|---|---|---|
| **[cube-jumper](cube-jumper/)** | 3-stage 3D platformer with double jump, dash, bounce pads, magma blocks, and medals. | Modular `src/levels/` & `src/models/`, 10 `128×128` `PSMT8` textures, 3D Checkpoint Totems, Goal Altar, GS Fog, `Synth` audio, and Memory Card (`SaveSlot` + 3D `cube_jumper.ico`). |
| **[dino-runner](dino-runner/)** | Faithful 2D Chrome Dino (`offline.js`) endless runner. | White-ink atlas with real GS Day/Night inversion, 7 Moon phases, Chromium multi-hitbox collision, 8-bit SPU2 audio (`Synth`), minimalist start menu, and voxel T-Rex 3D Memory Card icon (`dino.ico`). |
| **[cube-clicker](cube-clicker/)** | Incremental clicker inspired by the PS2 OSDSYS aesthetic. | Translucent 3D cube, orbiting spheres, shop, achievements, and native `Synth` sound effects. |

---

## 3D, Graphics & Engine

| Example | Description | Highlights |
|---|---|---|
| **[engine-demo](engine-demo/)** | Interactive showcase of the 2D/3D engine features. | 3D primitives, materials, fog, point light, shadows, `ps2::physics`, `FollowCamera`, `RenderTarget` PIP, `UiMenu`, `Synth`, `SaveSlot`, and 3D `Debug` overlay. |
| **[cube-3d](cube-3d/)** | Lightweight 3D scene with orbital camera and directional lighting. | VU1/GS pipeline, fluent `Entity` builder, smooth 60 FPS rotation. |
| **[raytracer-room](raytracer-room/)** | Real-time CPU raytracer running on the Emotion Engine. | Direct pixel writes into a dynamic `PSMCT32` GS texture in VRAM. |

---

## System, I/O, IOP Drivers & Networking

| Example | Description | Highlights |
|---|---|---|
| **[ps2-browser](ps2-browser/)** | Native PlayStation 2 web browser. | **HTTPS TLS 1.3** (`ps2-tls`), `ps2-net` TCP/IP, DNS cache, cookies, tabs, clickable links, `HtmlDocument`, and inline images (`PNG`/`JPEG`/`BMP`/`TGA`). |
| **[file-manager](file-manager/)** | File explorer across all PS2 storage devices. | `host:`, `mc0:`, `mc1:`, `mass:` (USB), `hdd0:`/`pfs0:`, and `cdrom0:`. |
| **[iop-tester](iop-tester/)** | Live diagnostic suite for the 7 native Rust IOP drivers. | Tests `rps2-core`, `rps2-dev9`, `rps2-smap`, `rps2-ata`, `rps2-usb`, and `rps2-audio`. |
| **[ps2-chat](ps2-chat/)** | E2EE TCP chat (ChaCha20-Poly1305) + passwordless Ed25519 login + MAC-bound MC vault. | `ps2::net`, `ps2-tls`, `SaveSlot`, `Synth` (SPU2), pixel-art sprites, `.ps2font`, bottom-docked 4-layer OSK, and configurable Python backend (`commands.json`). |
| **[ps2-media-player](ps2-media-player/)** | Real audio (`.wav`, `.ads`, `.vag`) and video (`.ps2vid`, `.avi` MJPEG + PCM) player. | `Music` (SPU2 AutoDMA), `Ps2VidDemuxer`, `AviDemuxer`, `rps2 cook-video` (`.mp4` → `.ps2vid`), fullscreen toggle, and seek. |
| **[pad-tester](pad-tester/)** | Full DualShock 2 controller visualizer. | Digital buttons, analog sticks with deadzone, `0..=255` pressure sensitivity, and dual rumble motors. |
| **[hello-ps2](hello-ps2/)** | Minimal 12-line application. | `#[ps2::main]`, formatted text, FPS, and EE RAM / GS VRAM telemetry. |
