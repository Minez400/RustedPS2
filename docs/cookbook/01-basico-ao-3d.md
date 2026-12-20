# Cookbook RustedPS2 — Parte 1: Do Hello World ao 3D Completo (Níveis 1 a 4)

> **Como usar:** Crie um projeto com `rps2 new demo -t 2d` (ou `-t 3d`), substitua `src/main.rs` pelo exemplo desejado e rode `rps2 dev`.
> Para armazenamento, HTTPS/TLS 1.3 e hardware low-level, siga para a **[Parte 2: Sistema, Internet & Hardware Avançado (Níveis 5 a 7)](02-sistema-internet-hardware.md)**.

---

## Nível 1 — Iniciante: Hello World, Cores e Telemetria

O programa mínimo em RustedPS2. O atributo `#[ps2::main]` configura o Graphics Synthesizer (640×448, 32-bit), double buffering, Z-buffer, Panic Screen e o `#[panic_handler]` automaticamente.

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main]
fn main() {
    // Aperte SELECT a qualquer momento para abrir o monitor de FPS/CPU/RAM/VRAM
    Debug::toggle_on(Btn::Select);

    while next_frame() {
        // Cor de fundo (alpha automático 0x80 = opaco no GS)
        set_clear_color(rgb(18, 26, 46));

        // Texto centralizado no topo e telemetria formatada sem alocação de heap
        text_center!(320, 32, 2.0, YELLOW, "RUSTEDPS2 HELLO WORLD");
        text_shadow!(32, 96, WHITE, "FPS: {:.1} ({:.2} ms) | CPU: {:.1}%", fps(), frame_time_ms(), cpu_usage());
        text!(32, 124, CYAN, "EE RAM livre: {} KB | VRAM livre: {} KB", free_ram_kb(), free_vram_kb());
        text!(32, 160, GRAY, "Pressione SELECT para alternar o painel de debug");
    }
}
```

**O que aprender aqui:**
- `while next_frame()` controla o loop a 60 FPS (NTSC) ou 50 FPS (PAL), sincronizando com o VSync e trocando os framebuffers sem tearing.
- `text!`, `text_shadow!` e `text_center!` formatam valores direto em stack sem precisar de `alloc::format!`.

---

## Nível 2 — 2D Interativo & DualShock 2 (Analógico, Pressão e Rumble)

Demonstra formas 2D aceleradas pelo GS, movimentação independente de framerate (`dt()`), sensibilidade à pressão exclusiva do **DualShock 2 (`0..=255`)**, vibração temporizada (`rumble_pulse`) e menu com `MenuState`.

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

        // Fundo com gradiente vertical por hardware (Gouraud)
        set_clear_color(rgb(10, 14, 24));
        Draw::rect_gradient(0.0, 0.0, 640.0, 448.0, rgb(16, 24, 48), rgb(8, 10, 20));

        if !paused {
            // Combina D-Pad + analógico esquerdo com zona morta (0.18)
            let [mx, my] = p0.move_axis();
            // Pressão analógica no botão X (0.0 a 1.0) controla turbo progressivo!
            let boost = 1.0 + p0.pressure_f32(Btn::Cross) * 2.0;
            let speed = 180.0 * boost * dt();

            px = (px + mx * speed).clamp(24.0, 584.0);
            py = (py + my * speed).clamp(24.0, 392.0);

            // Dispara vibração por 0.15s ao apertar Quadrado
            if p0.just_pressed(Btn::Square) {
                p0.rumble_pulse(true, 180, 0.15);
            }
        } else {
            // Navegação de menu pronta (D-Pad Cima/Baixo + X confirma + Círculo cancela)
            if let MenuAction::Confirmed(idx) = update_menu(&mut menu, 0) {
                if idx == 0 { paused = false; }
                if idx == 1 { px = 300.0; py = 200.0; paused = false; }
            }
        }

        // Desenha o jogador e uma barra mostrando a pressão do botão X
        let p_x = p0.pressure_f32(Btn::Cross);
        let player_color = lerp_color(CYAN, ORANGE, p_x);
        Draw::rect(px, py, 32.0, 32.0, player_color);
        Draw::rect_outline(px, py, 32.0, 32.0, 2.0, WHITE);

        text!(20, 20, WHITE, "Pressao [X]: {} / 255", p0.pressure_u8(Btn::Cross));
        draw_progress_bar(20.0, 42.0, 180.0, 14.0, p_x, rgb(35, 42, 60), GREEN);

        if paused {
            draw_panel(200.0, 140.0, 240.0, 160.0, rgba(15, 22, 38, 0x68), CYAN);
            text_center!(320, 156, YELLOW, "PAUSADO");
            let opts = ["Continuar", "Resetar Posicao", "Fechar"];
            for (i, label) in opts.iter().enumerate() {
                let col = if menu.selected() == i { YELLOW } else { WHITE };
                text_center!(320, 196.0 + (i as f32) * 28.0, col, "{}", label);
            }
        }
    }
}
```

---

## Nível 3 — Sprites Animados, Fontes PT-BR, TileMap, Camadas e Áudio SPU2

Coloque em `assets/`:
- `assets/tileset.png` (tiles 32×32, 8 colunas)
- `assets/hero.png` (spritesheet 4×2, células 32×32)
- `assets/font.ttf` (fonte TrueType — acentos PT-BR cozidos automaticamente!)
- `assets/jump.wav` (cozido automaticamente para `.vag` ADPCM SPU2)

```rust
#![no_std]
#![no_main]

use ps2::draw::{Color, Draw, Sprite, SpriteAnim, SpriteSheet, TileMap};
use ps2::prelude::*;

static LEVEL_TILES: [u16; 20 * 14] = [1; 20 * 14];

#[ps2::main(resolution = "640x448p", depth = 16)]
fn main() {
    // Ativa ordenação automática por camadas (Layer::Background ..= Layer::Debug)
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

        // Mesmo desenhando HUD antes do mapa, `on_layer` garante a ordem final correta!
        on_layer(Layer::HudFront, || {
            // Em fundos claros, use `tint_rgb(...)` para cor sRGB exata no GS Modulate!
            draw_panel(16.0, 12.0, 340.0, 38.0, rgb(245, 248, 255), rgb(180, 195, 220));
            text!(ui_font, 28, 22, tint_rgb(20, 35, 70), "Fase 1 — Ação e Pontuação!");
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

## Nível 4 — 3D Completo: Modelos, Câmera Orbital, 4 Luzes, SceneGraph e Sombras

Combina o mundo 3D de alto nível (`spawn_colored_cube`, `load_model`, `set_camera_orbit`, `set_directional_light`) com os blocos avançados `LightSystem`, `SceneGraph` e `ShadowProjector`.

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;
use ps2::render3d::{LightSlot, LightSystem, LightType, Render3d, SceneGraph, ShadowProjector, Transform3d};

#[ps2::main(resolution = "640x448p")]
fn main() {
    Render3d::set_view(60.0, 0.2, 200.0);

    // Iluminação hardware do mundo 3D
    set_ambient_light(0.22, 0.24, 0.30);
    set_directional_light(0, [0.5, 0.9, 0.4], rgb(255, 245, 220), 1.0);
    set_directional_light(1, [-0.6, 0.3, -0.5], rgb(80, 140, 255), 0.55);

    // Cria cubos na cena + carrega modelo opcional .obj/.gltf cozido
    let hero_cube = spawn_colored_cube([0.0, 0.5, 0.0], 1.2, rgb(80, 190, 255));
    let floor = spawn_colored_cube([0.0, -1.0, 0.0], 8.0, rgb(42, 48, 64));
    set_scale(floor, 4.0);
    let custom_mesh = load_model("ship.obj");

    // Hierarquia pai/filho (SceneGraph) + sombra planar
    let mut graph = SceneGraph::<16>::new();
    let base_node = graph.spawn_root(Transform3d::from_position([0.0, 0.5, 0.0])).unwrap();
    let satellite = graph.spawn_child(base_node, Transform3d::from_position([2.2, 0.4, 0.0])).unwrap();

    // Sistema de 4 luzes com luz pontual + especular Blinn-Phong para vértices procedurais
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

        // Rotaciona o cubo e atualiza a órbita no SceneGraph
        rotate(hero_cube, 0.4 * dt(), 1.1 * dt(), 0.0);
        graph.set_local_transform(base_node, Transform3d {
            position: [0.0, 0.5, 0.0],
            rotation: [0.0, elapsed_secs(), 0.0],
            scale: [1.0, 1.0, 1.0],
        });
        graph.update_world_matrices();

        // Calcula sombra projetada e cor sombreada para efeitos extras
        let shadow = ShadowProjector::new([0.0, 0.5, 0.0], 1.1, 0.0, [0.4, -1.0, 0.3]);
        let _shadow_quad = shadow.shadow_quad();
        let _sat_mat = graph.world_matrix(satellite);
        let _lit_col = lights.shade_vertex([0.0, 0.5, 0.0], [0.0, 1.0, 0.0], [0.0, 2.0, dist], WHITE);

        set_camera_orbit([0.0, 0.3, 0.0], yaw, pitch, dist);
        draw_scene();
        draw_model(custom_mesh, [2.4, 0.8, 0.0], [0.0, elapsed_secs(), 0.0], 0.8);

        text!(16, 16, WHITE, "3D VU1/GS | R-Stick: Orbitar | L1/R1: Zoom | FPS: {:.1}", fps());
    }
}
```

---

**Próxima parte →** **[Parte 2: Sistema, Memory Card 3D, HTTPS/TLS 1.3 e Hardware Avançado (Níveis 5 a 7)](02-sistema-internet-hardware.md)**
