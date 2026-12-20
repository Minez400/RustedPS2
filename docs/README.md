# Documentação Oficial — RustedPS2 SDK

Bem-vindo à documentação oficial do **RustedPS2**, um SDK modular em **Rust puro (`#![no_std]`)** para criar jogos, aplicativos e navegadores nativos no **PlayStation 2** (Emotion Engine MIPS R5900 + VU0/VU1 + GS + SPU2 + IOP).

---

## 🗺️ Mapa da Documentação

### 📖 Primeiros Passos & CLI
* 🚀 **[Primeiros Passos & Guia da CLI `rps2`](getting-started.md)**: Instalação do toolchain, criação de projetos (`rps2 new`), `rps2 dev`/`run`/`iso`/`verify`/`build-irx`, atributos de `#[ps2::main(...)]`, `rustedps2.ini` e Panic Screen.

### 🏛️ Arquitetura & Hardware
* ⚙️ **[Arquitetura & Hardware do PS2](architecture.md)**: Os 17 crates do workspace + 7 drivers IRX nativos em Rust, pipeline EE → VU1 → GIF → GS, mapa de memória (32 MB EE RAM, 16 KB Scratchpad, 4 MB VRAM, 2 MB SPU2), Crash Handlers e stack de rede nativo.
* 🗺️ **[Roadmap Mestre do RustedPS2](ROADMAP_RUSTEDPS2.md)**: Plano de evolução contínua do SDK, drivers IOP próprios e testes em hardware real.
* 🎯 **[Plano da Próxima Versão (`v0.2.0`)](NEXT_VERSION_V020.md)**: Auditoria real da `v0.1.0` com prioridades de ergonomia, rede/TLS, modularização, compliance e releases.

### 📚 Referência de APIs (por Módulo)
<a id="referencia-de-apis"></a>
* 📖 **[Índice Completo da API (`docs/api/`)](api/README.md)**: Visão geral dos 16 módulos da engine com escopo (`prelude` vs importável), exemplos e tabelas completas de funções.
* 🔁 **[Loop, Boot & Utilitários](api/loop-and-boot.md)** · 🖼️ **[Tela, Resoluções & Cores](api/screen.md)** · 🎨 **[Desenho 2D, Sprites & TileMap](api/draw-2d.md)** · 🔤 **[Texto & Fontes](api/text-and-fonts.md)**
* 🧊 **[Mundo 3D, Entidades & VU1](api/world-and-3d.md)** · 💡 **[Iluminação, Câmera, Fog & Sombras](api/lights-camera-fog.md)** · 📐 **[Matemática & Geometria](api/math.md)** · 💥 **[Física 3D AABB](api/physics.md)** · 🧭 **[UI de Console](api/ui.md)**
* 🔊 **[Áudio SPU2 & Sintetizador](api/audio-and-synth.md)** · 🎮 **[Controles & Input](api/pads-and-input.md)** · 💾 **[Memory Card & Saves](api/memory-card.md)** · ⚙️ **[Sistema, Arquivos & Archives](api/system-fs-archive.md)**
* 🌐 **[Rede, HTTP/HTTPS (TLS 1.3), JSON & HTML](api/network-and-tls.md)** · ✨ **[Partículas, Vídeo IPU, Debug & HW](api/particles-video-debug-hw.md)** · 🧩 **[Drivers IOP & Módulos IRX](api/iop-and-irx.md)**

### 🎮 Cookbook & Exemplos
* 📘 **[Cookbook Progressivo (Níveis 1 a 7)](examples-cookbook.md)**: Exemplos completos e comentados do básico ao avançado ([Parte 1](cookbook/01-basico-ao-3d.md) • [Parte 2](cookbook/02-sistema-internet-hardware.md)).
* 🕹️ **[Catálogo de Exemplos (`examples/`)](../examples/README.md)**: Todos os 13 projetos prontos com comandos e controles DualShock 2.

---

## ⚠️ 5 Regras de Ouro do Hardware PS2

1. **Alpha no GS vai de `0` a `0x80` (`128`), NÃO `0..=255`!**
   - `0x00` = transparente, `0x40` = 50% translúcido, `0x80` = 100% opaco.
   - Use `rgb(r, g, b)` (alpha automático `0x80`), `rgba(r, g, b, a_0_a_128)` ou `.with_alpha_f32(0.0..=1.0)`.
2. **Tint de Sprites e Fontes (`Modulate`) usa `0..=128` como `0.0×..=1.0×`!**
   - No GS, `128` (`0x80`) é `1.0×` e `255` é `2.0×` (superexposto).
   - Use sempre `tint_rgb(r, g, b)` / `Color::tint_hex(0xRRGGBB)` / `col.to_tint()` para colorir sprites ou texto, e `Color::NEUTRAL_TINT` para cor original.
3. **Alinhamento de 16 bytes (`Qword`) para DMA e buffers de VRAM/rede.**
   - O SDK alinha automaticamente `.rpak` e buffers internos; em APIs low-level (`ps2::raw::dma`), use `#[repr(C, align(16))]`.
4. **Orçamento estrito de memória sem swap.**
   - **EE RAM:** 32 MB | **Scratchpad:** 16 KB (`0x7000_0000`) | **GS VRAM:** 4 MB compartilhados (usar `depth = 16` libera ~1,7 MB extras) | **SPU2 RAM:** 2 MB | **IOP RAM:** 2 MB.
5. **Evite arrays gigantes na stack de `main()`.**
   - Buffers grandes (HTTP, framebuffers de software, HTML) devem ficar em `static` / `UnsafeCell`, nunca como variáveis locais gigantes na stack.

---

## 📦 Import Único: `use ps2::prelude::*;`

Os módulos públicos ficam organizados sob `ps2::`:

* `ps2::math` — `Vec2`, `Vec3`, `Quat`, `Vec4`, `Mat4`, `Frustum`, `sqrt`, `rsqrt`, `atan2`, `damp`, `lerp_angle`, `analog_curve`
* `ps2::physics` — `Collider`, `set_collider`, `move_and_slide`, `raycast_world`
* `ps2::ui` — `UiTheme`, `UiMenu`, `UiItem`, `UiEvent`, `Rect`
* `ps2::screen` — Resoluções, `Screen`, `Color`, `RenderTarget`, `VramBlockPool`, `BlendMode`, `TexFilter`
* `ps2::draw` — `Draw::batch`, `Sprite`, `SpriteSheet`, `TileMap`, `TextStyle`, `wrap_text_lines`
* `ps2::render3d` — `Entity`, `EntityExt`, `LightSlot`, `FogConfig`, `ShadowPlaneConfig`, `Render3d`, `FollowCamera`, `SceneGraph`, `VuProgramBuilder`
* `ps2::sound` — `Synth`, `SynthPreset`, `Sound`, `Sfx`, `AudioStream`, `AudsrvFmt`
* `ps2::system` — `System`, `Timer`, `ThreadHandle`, `Semaphore`, `Ps2Mutex`, `Ps2DateTime`
* `ps2::fs` / `ps2::archive` — `Fs`, `FileHandle`, `FxioFileHandle`, `Archive` (`.rpak`/`.tar`/`.zip`), `inflate_gzip`
* `ps2::mc` — `SaveSlot`, `probe_mc_port`, `McPort`, `McIconSys`, `write_cube_icon`, `write_static_icon`
* `ps2::pads` / `ps2::input` — `PadHandle`, `Btn`, `PadState`, Multitap, `UsbKeyboard`, `UsbMouse`
* `ps2::net` — `Http` (HTTPS TLS 1.3), `TcpSocket`, `UdpSocket`, `DnsCache`, `CookieJar`, `json`, `HtmlDocument`
* `ps2::particles` / `ps2::video` / `ps2::debug` — `ParticleEmitter`, `VideoPlayer`, `Debug`
* `ps2::hw` / `ps2::raw` — Acesso direto e seguro a registradores e crates internos
