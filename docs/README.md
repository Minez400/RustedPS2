# RustedPS2 Documentation

Learn how to write native **PlayStation 2** games and apps in pure `#![no_std]` Rust — organized into focused, easy-to-follow guides.

---

## Guides by Topic

| Guide | What You'll Learn | Key APIs |
|---|---|---|
| **[1. Getting Started](getting-started.md)** | Install Rust nightly + `rps2`, create a project, configure `#[ps2::main]`, and run in PCSX2 or on PS2. | `rps2 new/dev/run/iso`, `#[ps2::main]`, `rustedps2.ini` |
| **[2. Basics, Loop & Input](basics-and-input.md)** | 60 FPS game loop, timing, memory telemetry, DualShock 2 controls, rumble, USB HID, and console menus. | `next_frame`, `dt`, `pad(0)`, `Btn`, `UiMenu` |
| **[3. 2D, Sprites & Text](2d-sprites-and-text.md)** | GS colors (`0..=0x80`), batched shapes, sprites, animations, tilemaps, layers, offscreen targets, and fonts. | `Draw::batch`, `Sprite`, `TileMap`, `text!`, `TextStyle` |
| **[4. 3D, Lighting & Physics](3d-and-physics.md)** | Fluent 3D entities, `.obj` models, 4 lights, GS fog, shadows, cameras, AABB collisions, raycasts, and math. | `Entity`, `LightSystem`, `FollowCamera`, `move_and_slide` |
| **[5. Audio & Video](audio-and-video.md)** | Zero-asset synth, `.vag` SFX, one-line `.wav`/`.ads` background music, and `.ps2vid`/`.avi` video playback. | `Synth`, `Music`, `Sound`, `Ps2VidDemuxer`, `VideoPlayer` |
| **[6. Saves, Files & Networking](saves-files-and-net.md)** | Memory Card saves with 3D icons, USB/HDD/CD files, `.rpak`/`.zip` archives, system RTC, and HTTPS TLS 1.3. | `SaveSlot`, `Fs`, `Archive`, `System`, `Http`, `TcpSocket` |
| **[7. Debug, Particles & Hardware](debug-and-hardware.md)** | Live debug overlay, Panic Screen, 16 KB Scratchpad particles, microsecond profiling, and native IOP IRXs. | `Debug`, `ParticleEmitter`, `scope_us`, `ps2::hw` |

> Looking for full runnable projects? Browse all **13 examples** in **[examples/README.md](../examples/README.md)**.

---

## 5 PlayStation 2 Rules to Keep in Mind

1. **GS alpha is `0..=0x80` (`128`), not `0..=255`.**
   Use `rgb(r, g, b)` (opaque), `rgba(r, g, b, a_0_to_128)`, `rgba8(r, g, b, a_0_to_255)`, or `color.with_alpha_f32(0.5)`.
2. **Sprite & font tint (`Modulate`) uses `128` as `1.0×`.**
   Use `Color::NEUTRAL_TINT` for unmodified textures and `tint_rgb(r, g, b)` / `color.to_tint()` for colored tints.
3. **Zero heap allocations (`#![no_std]`).**
   Use fixed stack/static types like `StackStr<N>`, `text!(...)`, and `Entity`.
4. **Keep large buffers off `main()`'s stack.**
   Anything over ~8 KB (HTTP buffers, decoders, file readers) belongs in `static` / `StaticSlot<T>`.
5. **Respect hardware budgets.**
   EE RAM: **32 MB** · GS VRAM: **4 MB** (`depth = 16` frees ~1.7 MB) · SPU2 RAM: **2 MB** · IOP RAM: **2 MB**.
