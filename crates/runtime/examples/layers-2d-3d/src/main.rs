#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main]
fn main() {
    enable_layers(true);
    set_clear_color(rgb(8, 12, 24));
    set_camera([0.0, 1.8, 7.2], [0.0, 0.0, 0.0]);

    let world_block = spawn_colored_cube([0.0, 0.0, 0.0], 1.1, YELLOW);
    set_entity_layer(world_block, Layer::World3d);
    set_collision_mask(world_block, Layer::Actors.bit() | Layer::Effects.bit());

    let mut actor_pos = [-1.8f32, 0.0, 0.0];
    let actor = spawn_colored_cube(actor_pos, 0.85, CYAN);
    set_entity_layer(actor, Layer::Actors);
    set_collision_mask(actor, Layer::World3d.bit() | Layer::Effects.bit());

    let fx_cube = spawn_colored_cube([2.2, 0.5, 0.0], 0.55, MAGENTA);
    set_entity_layer(fx_cube, Layer::Effects);
    set_collision_mask(fx_cube, Layer::Actors.bit() | Layer::World3d.bit());

    let mut collide_with_world = true;
    let mut time = 0.0f32;

    while next_frame() {
        let step = dt();
        time += step;

        // Analog + D-Pad actor control
        let mut vx = pad(0).stick_x();
        let mut vy = -pad(0).stick_y();
        if pad(0).down(Btn::Right) {
            vx += 1.0;
        }
        if pad(0).down(Btn::Left) {
            vx -= 1.0;
        }
        if pad(0).down(Btn::Up) {
            vy += 1.0;
        }
        if pad(0).down(Btn::Down) {
            vy -= 1.0;
        }
        actor_pos[0] = (actor_pos[0] + vx * 2.5 * step).clamp(-3.0, 3.0);
        actor_pos[1] = (actor_pos[1] + vy * 2.5 * step).clamp(-1.8, 1.8);
        set_pos(actor, actor_pos);

        rotate(world_block, 0.0, 0.45 * step, 0.0);
        rotate(actor, 0.9 * step, 1.1 * step, 0.0);
        rotate(fx_cube, -1.2 * step, 1.6 * step, 0.5 * step);

        // Live layer visibility & collision-mask toggles
        if pad(0).just_pressed(Btn::Square) {
            let v = !is_layer_visible(Layer::World3d);
            set_layer_visible(Layer::World3d, v);
        }
        if pad(0).just_pressed(Btn::Triangle) {
            let v = !is_layer_visible(Layer::Actors);
            set_layer_visible(Layer::Actors, v);
        }
        if pad(0).just_pressed(Btn::Circle) {
            let v = !is_layer_visible(Layer::Effects);
            set_layer_visible(Layer::Effects, v);
        }
        if pad(0).just_pressed(Btn::Cross) {
            collide_with_world = !collide_with_world;
            let mask = if collide_with_world {
                Layer::World3d.bit() | Layer::Effects.bit()
            } else {
                Layer::Effects.bit()
            };
            set_collision_mask(actor, mask);
        }
        if pad(0).just_pressed(Btn::Start) {
            set_layer_visible(Layer::World3d, true);
            set_layer_visible(Layer::Actors, true);
            set_layer_visible(Layer::Effects, true);
        }

        let d2 = actor_pos[0] * actor_pos[0] + actor_pos[1] * actor_pos[1];
        let hit_world = entities_collide_layers(actor, world_block) && d2 < 2.1;

        // Intentionally submit OUT OF ORDER: HudFront -> Background -> 3D Scene -> HudBack/HudMid!
        on_layer(Layer::HudFront, || {
            text_center!(320, 18, WHITE, "ORDENAÇÃO POR 8 LAYERS (0..7) + MÁSCARA DE COLISÃO");
            text!(
                24,
                38,
                CYAN,
                "[Quadrado] L1:World={}  [Triângulo] L2:Actors={}  [Círculo] L3:FX={}",
                if is_layer_visible(Layer::World3d) { "ON" } else { "OFF" },
                if is_layer_visible(Layer::Actors) { "ON" } else { "OFF" },
                if is_layer_visible(Layer::Effects) { "ON" } else { "OFF" }
            );
            text!(
                24,
                54,
                YELLOW,
                "[X] Máscara Actor->World: {}  [Start] Mostrar Tudo  [D-Pad] Mover",
                if collide_with_world { "ATIVA" } else { "ISOLADA" }
            );
        });

        on_layer(Layer::Background, || {
            let band_w = 560.0;
            let offset = sin(time * 0.9) * 20.0;
            draw_rect(40.0 + offset, 120.0, band_w, 200.0, rgb(16, 26, 52));
            draw_panel(40.0 + offset, 120.0, band_w, 200.0, rgba(16, 26, 52, 96), BLUE);
        });

        draw_scene();

        on_layer(Layer::HudBack, || {
            let border = if hit_world { RED } else { GREEN };
            draw_panel(20.0, 340.0, 600.0, 36.0, rgba(8, 12, 24, 96), border);
        });

        on_layer(Layer::HudMid, || {
            if hit_world {
                text_center!(320, 353, RED, "COLISÃO DETECTADA NA CAMADA World3D!");
            } else if collide_with_world {
                text_center!(320, 353, GREEN, "Mova o cubo ciano até o cubo amarelo para colidir");
            } else {
                text_center!(320, 353, YELLOW, "Colisão L2<->L1 desativada pela máscara de layer");
            }
        });

        show_debug();
    }
}
