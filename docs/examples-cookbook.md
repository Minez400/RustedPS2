# Cookbook RustedPS2 — Do Básico ao Avançado (Estilo AthenaEnv)

Este cookbook apresenta **7 níveis progressivos** de código real, completo e verificável contra a API atual do SDK — organizado em duas partes enxutas para consulta rápida:

## Parte 1 — [Do Hello World ao 3D Completo (Níveis 1 a 4)](cookbook/01-basico-ao-3d.md)
| Nível | Tema | Principais APIs |
|---|---|---|
| **Nível 1** | Hello World, Cores & Telemetria | `#[ps2::main]`, `next_frame`, `set_clear_color`, `Debug::toggle_on`, `text!`, `text_center!`, `text_shadow!` |
| **Nível 2** | 2D Interativo & DualShock 2 | `Draw::rect_gradient`, `pad(0).move_axis`, `pressure_f32` (`0..=255`), `rumble_pulse`, `MenuState`, `update_menu` |
| **Nível 3** | Sprites, Fontes PT-BR, TileMap & Áudio | `SpriteSheet`, `SpriteAnim`, `Sprite`, `TileMap`, `enable_layers`/`on_layer`, `load_font`, `tint_rgb`, `load_sound`, `play_sound_ex` |
| **Nível 4** | 3D Completo, 4 Luzes, SceneGraph & Sombras | `Render3d`, `spawn_colored_cube`, `load_model`, `draw_model`, `set_camera_orbit`, `LightSystem`, `SceneGraph`, `ShadowProjector` |

## Parte 2 — [Sistema, Internet & Hardware Avançado (Níveis 5 a 7)](cookbook/02-sistema-internet-hardware.md)
| Nível | Tema | Principais APIs |
|---|---|---|
| **Nível 5** | Memory Card 3D, USB, HDD & RTC | `McPort`, `McIconSys`, `write_cube_icon`, `embed_usb_irx!`, `embed_hdd_irx!`, `Fs::mount_mass_with`, `System::clock`, `System::exit_to_browser` |
| **Nível 6** | Internet Real: HTTPS (TLS 1.3), JSON, HTML & Imagens | `embed_net_irx!`, `start_with_bundle`, `Http::get_truncated` (TLS 1.3 + GZIP), `json`, `HtmlDocument`, `decode_image_auto` (`PNG`/`JPEG`/`BMP`/`TGA`), `fit_dimensions`, `downsample_rgba_into_stride` |
| **Nível 7** | Hardware Low-Level (VRAM, Scratchpad 16 KB & VU1) | `Draw::create_rgba_texture`, `update_rgba_texture`, `init_scratchpad_emitter` (`0x7000_0000`), `ps2::frame`, `VuProgramBuilder`, `ps2::hw::timer::scope_us` |

---

## Projetos Completos no Workspace (`examples/`)

Todos os 13 exemplos reais compilam para MIPS R5900 e passam em `ps2-elf-check` via `rps2 verify`:
- **Iniciante & Controles:** [`hello-ps2`](../examples/hello-ps2/src/main.rs) · [`pad-tester`](../examples/pad-tester/src/main.rs) · [`iop-tester`](../examples/iop-tester/src/main.rs)
- **Jogos 2D & 3D:** [`cube-3d`](../examples/cube-3d/src/main.rs) · [`dino-runner`](../examples/dino-runner/src/main.rs) · [`engine-demo`](../examples/engine-demo/src/main.rs) · [`cube-clicker`](../examples/cube-clicker/src/main.rs) · [`cube-jumper`](../examples/cube-jumper/src/main.rs)
- **Apps, Mídia, Chat & Navegador HTTPS:** [`file-manager`](../examples/file-manager/src/main.rs) · [`raytracer-room`](../examples/raytracer-room/src/main.rs) · [`ps2-browser`](../examples/ps2-browser/src/main.rs) · [`ps2-chat`](../examples/ps2-chat/src/main.rs) · [`ps2-media-player`](../examples/ps2-media-player/src/main.rs)
