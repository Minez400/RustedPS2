# Complete API Reference — RustedPS2

> Official function-by-function reference covering all modules, builders, macros, and subsystems of the RustedPS2 PlayStation 2 engine.

---

## How to Import Modules

The `ps2` crate exposes two access patterns:

1. **Prelude (`use ps2::prelude::*;`)**: Automatically imports the main loop, fluent builders (`Entity`, `LightSlot`, `FogConfig`, `SaveSlot`, `Draw`, `Sprite`, `TextStyle`, `UiMenu`, `Synth`, `Music`), `pad()`, core math, colors, and `text!*` macros.
2. **Specialized Modules (`use ps2::<module>::*;`)**: Domain-specific submodules for advanced features (`ps2::physics`, `ps2::net`, `ps2::mc`, `ps2::video`, `ps2::hw`, `ps2::raw`, etc.).

---

## Engine Module Index

### Core, Video, 2D & Text
| Module | Import | Summary | Reference |
| :--- | :--- | :--- | :--- |
| **Boot, Loop & Telemetry** | `use ps2::prelude::*;` | `#[ps2::main(...)]`, `next_frame`, `dt`, `fps`, `memory_stats`, `StackStr`, and time formatters. | [View Reference](loop-and-boot.md) |
| **Screen, Resolutions & Color** | `ps2::screen` | `Screen`, 22 video modes (`240p`–`1080i`), `Rgba32`, `Color`, `RenderTarget`, and VRAM helpers. | [View Reference](screen.md) |
| **2D Drawing, Sprites & TileMaps** | `ps2::draw` | `Draw::batch`, `Sprite`, `SpriteSheet`, `TileMap`, `Layer`, `NineSlice`, and `PNG`/`JPEG`/`BMP`/`TGA` decoders. | [View Reference](draw-2d.md) |
| **Text & UTF-8 Fonts** | `use ps2::prelude::*;` | `text!*` macros, `text_styled!`, `TextStyle`, `.ps2font` fonts, measurement, and line wrapping. | [View Reference](text-and-fonts.md) |

### 3D Engine, Math, Physics & UI
| Module | Import | Summary | Reference |
| :--- | :--- | :--- | :--- |
| **3D World, Entities & VU1** | `ps2::render3d` | `Entity` builder, `EntityExt::update`, primitives, `.ps2mesh`, `Material`, `SceneGraph`, and `VuProgramBuilder`. | [View Reference](world-and-3d.md) |
| **Lights, Camera, Fog & Shadows** | `ps2::render3d` | `LightSlot`, `LightSystem`, `FogConfig`, `ShadowPlaneConfig`, `FollowCamera`, and `project_to_screen`. | [View Reference](lights-camera-fog.md) |
| **Math & Geometry** | `ps2::math` | `Vec2`, `Vec3`, `Quat`, `Mat4`, `Frustum`, COP1 `sqrt`/`rsqrt`/`atan2`, `damp`, `Rng32`, and `Rect`. | [View Reference](math.md) |
| **3D Physics & Raycasting** | `ps2::physics` | `Collider::solid_box`, `move_and_slide`, `raycast_world`, and AABB collision detection. | [View Reference](physics.md) |
| **Console UI** | `ps2::ui` | `UiTheme`, `UiMenu::update_p0`, `UiItem` (action, toggle, selector, slider), and `UiEvent`. | [View Reference](ui.md) |

### Audio, Input, Storage & System
| Module | Import | Summary | Reference |
| :--- | :--- | :--- | :--- |
| **SPU2 Audio & Synth** | `ps2::sound` | Built-in `Synth` (`audio = true`), `SynthPreset`, `Sound`, `Sfx` (`.vag`), `Music` (`.wav`/`.ads`/`.vag`), and `AudioStream`. | [View Reference](audio-and-synth.md) |
| **Controllers & USB HID** | `ps2::pads` / `ps2::input` | `pad(0)` (`PadHandle`), `Btn`, `nav_just_pressed`, `0..=255` pressure, rumble, Multitap, USB keyboard & mouse. | [View Reference](pads-and-input.md) |
| **Memory Card & 3D Icons** | `ps2::mc` | `SaveSlot` (CRC32 + `mc0:`/`mc1:`/`host:` + 3D `.ico`), `probe_mc_port`, `McPort`, and `McIconSys`. | [View Reference](memory-card.md) |
| **System, Threads, FS & Archives** | `ps2::system` / `ps2::fs` | `System`, `Timer`, EE Threads, `Ps2Mutex`, `Fs`, `FxioFileHandle`, `Archive` (`.rpak`/`.tar`/`.zip`), and GZIP. | [View Reference](system-fs-archive.md) |
| **Networking, HTTPS TLS 1.3 & HTML** | `ps2::net` | `embed_net_irx!`, `ps2-net` stack, DHCP, DNS, `TcpSocket`/`UdpSocket`, TLS 1.3 `Http`, JSON, and `HtmlDocument`. | [View Reference](network-and-tls.md) |
| **Particles, Video, Debug & HW** | `ps2::particles` / `debug` / `hw` | `ParticleEmitter` (16 KB Scratchpad), `VideoPlayer`, `Ps2VidDemuxer`/`AviDemuxer`, 2D/3D `Debug`, `ps2::hw`, and `ps2::raw`. | [View Reference](particles-video-debug-hw.md) |
| **IOP Drivers & IRX Modules** | `ps2-iop` / `ps2-irx` / `iop/*` | Pure-Rust IRX toolchain, 7 native drivers (`smap`, `dev9`, `ata`, `usb`, `audio`, `core`, `ips`), and MIPS-I verifier. | [View Reference](iop-and-irx.md) |
