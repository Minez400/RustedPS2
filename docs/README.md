# Official Documentation — RustedPS2 SDK

Welcome to the official documentation for **RustedPS2**, a modular **pure-Rust (`#![no_std]`)** SDK for building native games, applications, and web browsers for the **PlayStation 2** (Emotion Engine MIPS R5900 + VU0/VU1 + GS + SPU2 + IOP).

---

## Documentation Map

### Getting Started & CLI
* **[Getting Started & `rps2` CLI Guide](getting-started.md)**: Toolchain setup, creating projects (`rps2 new`), `rps2 dev`/`run`/`iso`/`verify`/`build-irx`, `#[ps2::main(...)]` attributes, `rustedps2.ini`, and Panic Screen.

### Architecture & Hardware
* **[Architecture & PS2 Hardware](architecture.md)**: The 17 workspace crates + 7 native Rust IRX drivers, EE → VU1 → GIF → GS pipeline, memory map (32 MB EE RAM, 16 KB Scratchpad, 4 MB VRAM, 2 MB SPU2), Crash Handlers, and native networking stack.

### API Reference (by Module)
<a id="referencia-de-apis"></a>
* **[Complete API Index (`docs/api/`)](api/README.md)**: Overview of all 16 engine modules with import scope (`prelude` vs explicit module), examples, and full function tables.
* **[Loop, Boot & Utilities](api/loop-and-boot.md)** · **[Screen, Resolutions & Colors](api/screen.md)** · **[2D Drawing, Sprites & TileMap](api/draw-2d.md)** · **[Text & Fonts](api/text-and-fonts.md)**
* **[3D World, Entities & VU1](api/world-and-3d.md)** · **[Lighting, Camera, Fog & Shadows](api/lights-camera-fog.md)** · **[Math & Geometry](api/math.md)** · **[3D AABB Physics](api/physics.md)** · **[Console UI](api/ui.md)**
* **[SPU2 Audio & Synth](api/audio-and-synth.md)** · **[Controllers & Input](api/pads-and-input.md)** · **[Memory Card & Saves](api/memory-card.md)** · **[System, Files & Archives](api/system-fs-archive.md)**
* **[Networking, HTTP/HTTPS (TLS 1.3), JSON & HTML](api/network-and-tls.md)** · **[Particles, IPU Video, Debug & HW](api/particles-video-debug-hw.md)** · **[IOP Drivers & IRX Modules](api/iop-and-irx.md)**

### Cookbook & Examples
* **[Progressive Cookbook (Levels 1 to 7)](examples-cookbook.md)**: Complete, commented examples from basics to advanced hardware ([Part 1](cookbook/01-basics-to-3d.md) • [Part 2](cookbook/02-system-internet-hardware.md)).
* **[Examples Catalog (`examples/`)](../examples/README.md)**: All 13 ready-to-run projects with DualShock 2 controls and build commands.

---

## 5 Golden Rules of PS2 Hardware

1. **GS alpha ranges from `0` to `0x80` (`128`), NOT `0..=255`!**
   - `0x00` = transparent, `0x40` = 50% translucent, `0x80` = 100% opaque.
   - Use `rgb(r, g, b)` (automatic `0x80` alpha), `rgba(r, g, b, a_0_to_128)`, `rgba8(r, g, b, a_0_to_255)`, or `.with_alpha_f32(0.0..=1.0)`.
2. **Sprite and font tint (`Modulate`) uses `0..=128` as `0.0×..=1.0×`!**
   - On the GS, `128` (`0x80`) is `1.0×` and `255` is `2.0×` (overbright).
   - Always use `tint_rgb(r, g, b)` / `Color::tint_hex(0xRRGGBB)` / `col.to_tint()` to tint sprites or text, and `Color::NEUTRAL_TINT` for unmodified colors.
3. **16-byte (`Qword`) alignment for DMA and VRAM/network buffers.**
   - The SDK automatically aligns `.rpak` packs and internal buffers; on low-level APIs (`ps2::raw::dma`), use `#[repr(C, align(16))]`.
4. **Strict memory budget with no swap.**
   - **EE RAM:** 32 MB | **Scratchpad:** 16 KB (`0x7000_0000`) | **GS VRAM:** 4 MB shared (`depth = 16` frees ~1.7 MB) | **SPU2 RAM:** 2 MB | **IOP RAM:** 2 MB.
5. **Avoid giant arrays on `main()`'s stack.**
   - Large buffers (HTTP, software framebuffers, HTML, buffered file readers) belong in `static` / `UnsafeCell`, never as large stack locals.

---

## Single Import: `use ps2::prelude::*;`

Public modules live under `ps2::`:

* `ps2::math` — `Vec2`, `Vec3`, `Quat`, `Vec4`, `Mat4`, `Frustum`, `sqrt`, `rsqrt`, `atan2`, `damp`, `lerp_angle`, `analog_curve`
* `ps2::physics` — `Collider`, `set_collider`, `move_and_slide`, `raycast_world`
* `ps2::ui` — `UiTheme`, `UiMenu`, `UiItem`, `UiEvent`, `Rect`
* `ps2::screen` — Resolutions, `Screen`, `Color`, `RenderTarget`, `VramBlockPool`, `BlendMode`, `TexFilter`
* `ps2::draw` — `Draw::batch`, `Sprite`, `SpriteSheet`, `TileMap`, `TextStyle`, `wrap_text_lines`
* `ps2::render3d` — `Entity`, `EntityExt`, `LightSlot`, `FogConfig`, `ShadowPlaneConfig`, `Render3d`, `FollowCamera`, `SceneGraph`, `VuProgramBuilder`
* `ps2::sound` — `Synth`, `SynthPreset`, `Sound`, `Sfx`, `Music`, `AudioStream`, `AudsrvFmt`
* `ps2::system` — `System`, `Timer`, `ThreadHandle`, `Semaphore`, `Ps2Mutex`, `Ps2DateTime`
* `ps2::fs` / `ps2::archive` — `Fs`, `FileHandle`, `FxioFileHandle`, `Archive` (`.rpak`/`.tar`/`.zip`), `inflate_gzip`
* `ps2::mc` — `SaveSlot`, `probe_mc_port`, `McPort`, `McIconSys`, `write_cube_icon`, `write_static_icon`
* `ps2::pads` / `ps2::input` — `PadHandle`, `Btn`, `PadState`, Multitap, `UsbKeyboard`, `UsbMouse`
* `ps2::net` — `Http` (HTTPS TLS 1.3), `TcpSocket`, `UdpSocket`, `DnsCache`, `CookieJar`, `json`, `HtmlDocument`
* `ps2::particles` / `ps2::video` / `ps2::debug` — `ParticleEmitter`, `VideoPlayer`, `Ps2VidDemuxer`, `AviDemuxer`, `Debug`
* `ps2::hw` / `ps2::raw` — Safe direct access to hardware registers and internal crates
