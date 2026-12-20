# 📚 Referência Completa de APIs — RustedPS2

> Referência oficial função-por-função de todos os módulos, builders, macros e subsistemas da engine RustedPS2 para PlayStation 2.

---

## 🧭 Como Usar os Módulos

O crate `ps2` expõe duas formas de acesso:

1. **🌍 Prelude (`use ps2::prelude::*;`)**: Importa automaticamente o loop principal, builders fluentes (`Entity`, `LightSlot`, `FogConfig`, `SaveSlot`, `Draw`, `Sprite`, `TextStyle`, `UiMenu`, `Synth`), `pad()`, matemática básica, cores e macros `text!*`.
2. **📥 Módulos Especializados (`use ps2::<modulo>::*;`)**: Submódulos organizados por domínio para recursos avançados (`ps2::physics`, `ps2::net`, `ps2::mc`, `ps2::video`, `ps2::hw`, `ps2::raw`, etc.).

---

## 📦 Índice de Módulos da Engine

### 🎨 Núcleo, Vídeo, 2D & Texto
| Módulo | Acesso | Descrição | Documentação |
| :--- | :--- | :--- | :--- |
| **⏱️ Boot, Loop & Telemetria** | `use ps2::prelude::*;` | `#[ps2::main(...)]`, `next_frame`, `dt`, `fps`, `memory_stats`, `StackStr` e formatadores de tempo. | [Ver Referência](loop-and-boot.md) |
| **📺 Tela, Resoluções & Cor** | `ps2::screen` | `Screen`, 22 modos de vídeo (`240p`–`1080i`), `Rgba32`, `Color`, `RenderTarget` e VRAM. | [Ver Referência](screen.md) |
| **🖌️ Desenho 2D, Sprites & Mapas** | `ps2::draw` | `Draw::batch`, `Sprite`, `SpriteSheet`, `TileMap`, `Layer`, `NineSlice` e decoders `PNG`/`JPEG`/`BMP`/`TGA`. | [Ver Referência](draw-2d.md) |
| **🔤 Texto & Fontes PT-BR** | `use ps2::prelude::*;` | Macros `text!*`, `text_styled!`, `TextStyle`, fontes `.ps2font`, medição e quebra de linha. | [Ver Referência](text-and-fonts.md) |

### 🧊 Motor 3D, Matemática, Física & UI
| Módulo | Acesso | Descrição | Documentação |
| :--- | :--- | :--- | :--- |
| **🧊 Mundo 3D, Entidades & VU1** | `ps2::render3d` | `Entity` builder, `EntityExt::update`, primitivas, `.ps2mesh`, `Material`, `SceneGraph` e `VuProgramBuilder`. | [Ver Referência](world-and-3d.md) |
| **💡 Luzes, Câmera, Fog & Sombras** | `ps2::render3d` | `LightSlot`, `LightSystem`, `FogConfig`, `ShadowPlaneConfig`, `FollowCamera` e `project_to_screen`. | [Ver Referência](lights-camera-fog.md) |
| **📐 Matemática & Geometria** | `ps2::math` | `Vec2`, `Vec3`, `Quat`, `Mat4`, `Frustum`, COP1 `sqrt`/`rsqrt`/`atan2`, `damp`, `Rng32` e `Rect`. | [Ver Referência](math.md) |
| **🧱 Física 3D & Raycast** | `ps2::physics` | `Collider::solid_box`, `move_and_slide`, `raycast_world` e detecção de colisões AABB. | [Ver Referência](physics.md) |
| **🧭 Interface de Console (UI)** | `ps2::ui` | `UiTheme`, `UiMenu::update_p0`, `UiItem` (ação, toggle, seletor, slider) e `UiEvent`. | [Ver Referência](ui.md) |

### 🔊 Áudio, Controles, Armazenamento & Sistema
| Módulo | Acesso | Descrição | Documentação |
| :--- | :--- | :--- | :--- |
| **🔊 Áudio SPU2 & Sintetizador** | `ps2::sound` | `Synth` integrado (`audio = true`), `SynthPreset`, `Sound`, `Sfx` (`.vag`) e `AudioStream` (`.wav`). | [Ver Referência](audio-and-synth.md) |
| **🎮 Controles & USB HID** | `ps2::pads` / `ps2::input` | `pad(0)` (`PadHandle`), `Btn`, `nav_just_pressed`, pressão `0..=255`, vibração, Multitap, teclado e mouse USB. | [Ver Referência](pads-and-input.md) |
| **💾 Memory Card & Ícones 3D** | `ps2::mc` | `SaveSlot` (CRC32 + `mc0:`/`mc1:`/`host:` + `.ico` 3D), `probe_mc_port`, `McPort` e `McIconSys`. | [Ver Referência](memory-card.md) |
| **💻 Sistema, Threads, FS & Arquivos** | `ps2::system` / `ps2::fs` | `System`, `Timer`, Threads EE, `Ps2Mutex`, `Fs`, `FxioFileHandle`, `Archive` (`.rpak`/`.tar`/`.zip`) e GZIP. | [Ver Referência](system-fs-archive.md) |
| **🌐 Rede, HTTPS TLS 1.3 & HTML** | `ps2::net` | `embed_net_irx!`, pilha `ps2-net`, DHCP, DNS, `TcpSocket`/`UdpSocket`, `Http` TLS 1.3, JSON e `HtmlDocument`. | [Ver Referência](network-and-tls.md) |
| **✨ Partículas, Vídeo, Debug & HW** | `ps2::particles` / `debug` / `hw` | `ParticleEmitter` (Scratchpad 16 KB), `VideoPlayer` IPU, `Debug` 2D/3D, `ps2::hw` e `ps2::raw`. | [Ver Referência](particles-video-debug-hw.md) |
| **🧩 Drivers IOP & Módulos IRX** | `ps2-iop` / `ps2-irx` / `iop/*` | Toolchain IRX 100% em Rust puro, 7 drivers nativos (`smap`, `dev9`, `ata`, `usb`, `audio`, `core`, `ips`) e verificador MIPS I. | [Ver Referência](iop-and-irx.md) |
