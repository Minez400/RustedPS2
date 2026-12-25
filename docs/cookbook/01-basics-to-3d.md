# RustedPS2 Cookbook — Part 1: From Hello World to Full 3D (Levels 1–4)

> **How to use:** Create a project with `rps2 new demo -t 2d` (or `-t 3d`), replace `src/main.rs` with any snippet below, and run `rps2 dev`.
> For storage, HTTPS/TLS 1.3, and low-level hardware, continue to **[Part 2: System, Internet & Advanced Hardware (Levels 5–7)](02-system-internet-hardware.md)**.

---

## Level 1 — Beginner: Hello World, Colors & Telemetry

The minimal RustedPS2 app. `#[ps2::main]` automatically configures the Graphics Synthesizer (640×448, 32-bit), double buffering, Z-buffer, Panic Screen, and `#[panic_handler]`.

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main]
fn main() {
    // Press SELECT at any time to toggle the FPS/CPU/RAM/VRAM overlay
    Debug::toggle_on(Btn::Select);

    while next_frame() {
        // Background clear color (automatic 0x80 alpha = opaque on GS)
        set_clear_color(rgb(18, 26, 46));

        // Centered header and zero-heap formatted telemetry
        text_center!(320, 32, 2.0, YELLOW, "RUSTEDPS2 HELLO WORLD");
        text_shadow!(32, 96, WHITE, "FPS: {:.1} ({:.2} ms) | CPU: {:.1}%", fps(), frame_time_ms(), cpu_usage());
        text!(32, 124, CYAN, "Free EE RAM: {} KB | Free VRAM: {} KB", free_ram_kb(), free_vram_kb());
        text!(32, 160, GRAY, "Press SELECT to toggle the debug overlay");
    }
}
```

**Key takeaways:**
- `while next_frame()` drives the 60 FPS (NTSC) or 50 FPS (PAL) loop, syncing to VBlank and swapping framebuffers tear-free.
- `text!`, `text_shadow!`, and `text_center!` format directly on the stack with no `alloc::format!`.

---

## Level 2 — Interactive 2D & DualShock 2 (Analog, Pressure & Rumble)

Demonstrates GS-accelerated 2D primitives, frame-rate-independent movement (`dt()`), **DualShock 2 analog button pressure (`0..=255`)**, timed rumble (`rumble_pulse`), and `MenuState`.

```rust
#![no_std]
#![no_main]

use ps2::draw::Draw;
use ps2::prelude::*;

#[ps2::main(resolution = "640x448p", depth = 32)]
fn main() {
    let mut px = 300.0_f32;
    let mut py = 200.0_f32;
    let mut menu = MenuState::new(3);
    let mut paused = false;

    while next_frame() {
        let p0 = pad(0);
        if p0.just_pressed(Btn::Start) {
            paused = !paused;
        }

        // Hardware vertical Gouraud gradient background
        set_clear_color(rgb(10, 14, 24));
        Draw::rect_gradient(0.0, 0.0, 640.0, 448.0, rgb(16, 24, 48), rgb(8, 10, 20));

        if !paused {
            // Combines D-Pad + left analog stick with radial deadzone
            let [mx, my] = p0.move_axis();
            // Analog pressure on Cross (0.0..=1.0) controls progressive boost
            let boost = 1.0 + p0.pressure_f32(Btn::Cross) * 2.0;
            let speed = 180.0 * boost * dt();

            px = (px + mx * speed).clamp(24.0, 584.0);
            py = (py + my * speed).clamp(24.0, 392.0);

            // Timed rumble pulse (150 ms) on Square
            if p0.just_pressed(Btn::Square) {
                p0.rumble_pulse(true, 180, 0.15);
            }
        } else {
            // Ready-to-use menu navigation (D-Pad Up/Down + Cross confirm + Circle cancel)
            if let MenuAction::Confirmed(idx) = update_menu(&mut menu, 0) {
                if idx == 0 { paused = false; }
                if idx == 1 { px = 300.0; py = 200.0; paused = false; }
            }
        }

        // Draw player square and Cross pressure meter
        let p_x = p0.pressure_f32(Btn::Cross);
        let player_color = lerp_color(CYAN, ORANGE, p_x);
        Draw::rect(px, py, 32.0, 32.0, player_color);
        Draw::rect_outline(px, py, 32.0, 32.0, 2.0, WHITE);

        text!(20, 20, WHITE, "[X] Pressure: {} / 255", p0.pressure_u8(Btn::Cross));
        draw_progress_bar(20.0, 42.0, 180.0, 14.0, p_x, rgb(35, 42, 60), GREEN);

        if paused {
            draw_panel(200.0, 140.0, 240.0, 160.0, rgba(15, 22, 38, 0x68), CYAN);
            text_center!(320, 156, YELLOW, "PAUSED");
            let opts = ["Resume", "Reset Position", "Close"];
            for (i, label) in opts.iter().enumerate() {
                let col = if menu.selected() == i { YELLOW } else { WHITE };
                text_center!(320, 196.0 + (i as f32) * 28.0, col, "{}", label);
            }
        }
    }
}
```

---

## Level 3 — Animated Sprites, UTF-8 Fonts, TileMaps, Layers & SPU2 Audio

Place these files under `assets/`:
- `assets/tileset.png` (32×32 tiles, 8 columns)
- `assets/hero.png` (4×2 spritesheet, 32×32 cells)
- `assets/font.ttf` (TrueType font — Latin/accented glyphs auto-cooked)
- `assets/jump.wav` (auto-cooked to Sony `.vag` ADPCM for SPU2)

```rust
#![no_std]
#![no_main]

use ps2::draw::{Color, Draw, Sprite, SpriteAnim, SpriteSheet, TileMap};
use ps2::prelude::*;

static LEVEL_TILES: [u16; 20 * 14] = [1; 20 * 14];

#[ps2::main(resolution = "640x448p", depth = 16)]
fn main() {
    // Enable automatic layer sorting (Layer::Background ..= Layer::Debug)
    enable_layers(true);

    let tileset = load_image("tileset.png");
    let hero_tex = load_image("hero.png");
    let ui_font = load_font("font.ttf");
    let sfx_jump = load_sound("jump.wav");

    let map = TileMap::new(20, 14, 32, 32, 8, &LEVEL_TILES);
    let sheet = SpriteSheet::grid(hero_tex, 32, 32, 4, 2);
    let mut anim = SpriteAnim::new(0, 4, 10.0, true);
    let mut cam_x = 0.0_f32;
    let mut facing_left = false;

    while next_frame() {
        set_clear_color(rgb(20, 28, 44));

        let [mx, _] = pad(0).move_axis();
        cam_x = (cam_x + mx * 140.0 * dt()).clamp(0.0, 256.0);
        if mx < -0.1 { facing_left = true; }
        if mx > 0.1 { facing_left = false; }

        if pad(0).just_pressed(Btn::Cross) {
            play_sound_ex(sfx_jump, 0.9, 0.0);
        }

        // Even when submitted before the map, `on_layer` guarantees proper final draw order
        on_layer(Layer::HudFront, || {
            // On light panels, use `tint_rgb(...)` for exact sRGB under GS Modulate
            draw_panel(16.0, 12.0, 340.0, 38.0, rgb(245, 248, 255), rgb(180, 195, 220));
            text!(ui_font, 28, 22, tint_rgb(20, 35, 70), "Stage 1 — Action & Score!");
        });

        on_layer(Layer::Background, || {
            let _drawn = Draw::tilemap(tileset, &map, cam_x, 0.0, Color::NEUTRAL_TINT);
        });

        on_layer(Layer::Actors, || {
            let frame = anim.step(dt());
            Sprite::region(hero_tex, sheet.uv_rect(frame))
                .at(280.0, 220.0)
                .scale(2.0)
                .flip_x(facing_left)
                .tint(Color::NEUTRAL_TINT)
                .draw();
        });
    }
}
```

---

## Level 4 — Full 3D: Models, Orbital Camera, 4 Lights, SceneGraph & Shadows

Combines the high-level 3D world (`spawn_colored_cube`, `load_model`, `set_camera_orbit`, `set_directional_light`) with `LightSystem`, `SceneGraph`, and `ShadowProjector`.

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;
use ps2::render3d::{LightSlot, LightSystem, LightType, Render3d, SceneGraph, ShadowProjector, Transform3d};

#[ps2::main(resolution = "640x448p")]
fn main() {
    Render3d::set_view(60.0, 0.2, 200.0);

    // Hardware 3D world lighting
    set_ambient_light(0.22, 0.24, 0.30);
    set_directional_light(0, [0.5, 0.9, 0.4], rgb(255, 245, 220), 1.0);
    set_directional_light(1, [-0.6, 0.3, -0.5], rgb(80, 140, 255), 0.55);

    // Spawn scene cubes + load an optional cooked .obj/.gltf mesh
    let hero_cube = spawn_colored_cube([0.0, 0.5, 0.0], 1.2, rgb(80, 190, 255));
    let floor = spawn_colored_cube([0.0, -1.0, 0.0], 8.0, rgb(42, 48, 64));
    set_scale(floor, 4.0);
    let custom_mesh = load_model("ship.obj");

    // Parent/child hierarchy (SceneGraph) + planar shadow
    let mut graph = SceneGraph::<16>::new();
    let base_node = graph.spawn_root(Transform3d::from_position([0.0, 0.5, 0.0])).unwrap();
    let satellite = graph.spawn_child(base_node, Transform3d::from_position([2.2, 0.4, 0.0])).unwrap();

    // 4-light system with point light + Blinn-Phong specular for procedural vertices
    let mut lights = LightSystem::new([0.15, 0.15, 0.20]);
    lights.set_light(0, LightSlot {
        enabled: true,
        kind: LightType::Point,
        position: [2.0, 2.5, 1.5],
        diffuse: [1.0, 0.6, 0.2],
        specular: [0.9, 0.7, 0.4],
        shininess: 32.0,
        attenuation: [1.0, 0.12, 0.05],
        ..LightSlot::DISABLED
    });

    let mut yaw = 0.4_f32;
    let mut pitch = 0.35_f32;
    let mut dist = 6.5_f32;

    while next_frame() {
        set_clear_color(rgb(12, 16, 28));

        let [rx, ry] = pad(0).right_stick_deadzone(0.15);
        yaw += rx * 2.0 * dt();
        pitch = (pitch + ry * 1.4 * dt()).clamp(-1.2, 1.2);
        if pad(0).down(Btn::L1) { dist = (dist + 4.0 * dt()).min(15.0); }
        if pad(0).down(Btn::R1) { dist = (dist - 4.0 * dt()).max(2.5); }

        // Rotate cube and update SceneGraph orbit
        rotate(hero_cube, 0.4 * dt(), 1.1 * dt(), 0.0);
        graph.set_local_transform(base_node, Transform3d {
            position: [0.0, 0.5, 0.0],
            rotation: [0.0, elapsed_secs(), 0.0],
            scale: [1.0, 1.0, 1.0],
        });
        graph.update_world_matrices();

        // Compute projected shadow and shaded vertex color for extra effects
        let shadow = ShadowProjector::new([0.0, 0.5, 0.0], 1.1, 0.0, [0.4, -1.0, 0.3]);
        let _shadow_quad = shadow.shadow_quad();
        let _sat_mat = graph.world_matrix(satellite);
        let _lit_col = lights.shade_vertex([0.0, 0.5, 0.0], [0.0, 1.0, 0.0], [0.0, 2.0, dist], WHITE);

        set_camera_orbit([0.0, 0.3, 0.0], yaw, pitch, dist);
        draw_scene();
        draw_model(custom_mesh, [2.4, 0.8, 0.0], [0.0, elapsed_secs(), 0.0], 0.8);

        text!(16, 16, WHITE, "3D VU1/GS | R-Stick: Orbit | L1/R1: Zoom | FPS: {:.1}", fps());
    }
}
```

---

**Next part →** **[Part 2: System, 3D Memory Card, HTTPS/TLS 1.3 & Advanced Hardware (Levels 5–7)](02-system-internet-hardware.md)**
