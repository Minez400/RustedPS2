# RustedPS2 Cookbook — Basics to Advanced

This cookbook walks through **7 progressive levels** of real, verifiable code matching the current SDK API — split into two concise parts for quick reference:

## Part 1 — [From Hello World to Full 3D (Levels 1–4)](cookbook/01-basics-to-3d.md)
| Level | Topic | Key APIs |
|---|---|---|
| **Level 1** | Hello World, Colors & Telemetry | `#[ps2::main]`, `next_frame`, `set_clear_color`, `Debug::toggle_on`, `text!`, `text_center!`, `text_shadow!` |
| **Level 2** | Interactive 2D & DualShock 2 | `Draw::rect_gradient`, `pad(0).move_axis`, `pressure_f32` (`0..=255`), `rumble_pulse`, `MenuState`, `update_menu` |
| **Level 3** | Sprites, UTF-8 Fonts, TileMap & Audio | `SpriteSheet`, `SpriteAnim`, `Sprite`, `TileMap`, `enable_layers`/`on_layer`, `load_font`, `tint_rgb`, `load_sound`, `play_sound_ex` |
| **Level 4** | Full 3D, 4 Lights, SceneGraph & Shadows | `Render3d`, `spawn_colored_cube`, `load_model`, `draw_model`, `set_camera_orbit`, `LightSystem`, `SceneGraph`, `ShadowProjector` |

## Part 2 — [System, Internet & Advanced Hardware (Levels 5–7)](cookbook/02-system-internet-hardware.md)
| Level | Topic | Key APIs |
|---|---|---|
| **Level 5** | 3D Memory Card, USB, HDD & RTC | `McPort`, `McIconSys`, `write_cube_icon`, `embed_usb_irx!`, `embed_hdd_irx!`, `Fs::mount_mass_with`, `System::clock`, `System::exit_to_browser` |
| **Level 6** | Real Internet: HTTPS (TLS 1.3), JSON, HTML & Images | `embed_net_irx!`, `start_with_bundle`, `Http::get_truncated` (TLS 1.3 + GZIP), `json`, `HtmlDocument`, `decode_image_auto` (`PNG`/`JPEG`/`BMP`/`TGA`), `fit_dimensions`, `downsample_rgba_into_stride` |
| **Level 7** | Low-Level Hardware (VRAM, 16 KB Scratchpad & VU1) | `Draw::create_rgba_texture`, `update_rgba_texture`, `init_scratchpad_emitter` (`0x7000_0000`), `ps2::frame`, `VuProgramBuilder`, `ps2::hw::timer::scope_us` |

---

## Complete Projects in `examples/`

All 13 examples compile for MIPS R5900 and pass `ps2-elf-check` via `rps2 verify`:
- **Starter & Input:** [`hello-ps2`](../examples/hello-ps2/src/main.rs) · [`pad-tester`](../examples/pad-tester/src/main.rs) · [`iop-tester`](../examples/iop-tester/src/main.rs)
- **2D & 3D Games:** [`cube-3d`](../examples/cube-3d/src/main.rs) · [`dino-runner`](../examples/dino-runner/src/main.rs) · [`engine-demo`](../examples/engine-demo/src/main.rs) · [`cube-clicker`](../examples/cube-clicker/src/main.rs) · [`cube-jumper`](../examples/cube-jumper/src/main.rs)
- **Apps, Media, Chat & HTTPS Browser:** [`file-manager`](../examples/file-manager/src/main.rs) · [`raytracer-room`](../examples/raytracer-room/src/main.rs) · [`ps2-browser`](../examples/ps2-browser/src/main.rs) · [`ps2-chat`](../examples/ps2-chat/src/main.rs) · [`ps2-media-player`](../examples/ps2-media-player/src/main.rs)
