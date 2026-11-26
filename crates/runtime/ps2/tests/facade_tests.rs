use ps2::prelude::*;

#[ps2::script]
pub struct TestSpinner {
    pub speed: f32,
}

#[ps2::main]
fn dummy_macro_entry_compiles() {
    let _ = free_ram_kb();
}

#[test]
fn facade_loop_telemetry_resolution_and_text_macro_work_on_host() {
    assert_eq!(<TestSpinner as ps2::__rt::ScriptType>::SCRIPT_NAME, "TestSpinner");

    let mut seen_frames = 0u32;
    let mut saw_res_change = false;
    let mut free_ram = 0usize;

    ps2::__rt::run_headless_frames(AppConfig::default(), 3, || {
        let cube = spawn_cube([0.0, 0.0, 0.0], 1.25);

        while next_frame() {
            seen_frames += 1;
            rotate(cube, 0.1, 0.2, 0.0);

            if seen_frames == 2 {
                set_resolution(Res::Ntsc320x224);
                saw_res_change = resolution_name() == "320x224 NI";
            }

            let _ = pad(0).down(Btn::Cross);
            free_ram = free_ram_kb();
            draw_scene();
            text!(24, 24, WHITE, "Frame {} FPS {:.1}", seen_frames, fps());
            text!(24, 40, "RAM {} KB VRAM {} KB", free_ram, free_vram_kb());
            text_scaled!(320, 60, 2.0, YELLOW, "Olá PS2!");
            text_center!(320, 96, CYAN, "Centralizado: Ação");
            text_right!(620, 112, GREEN, "Pts: 999");
            text_shadow!(24, 140, WHITE, "Sombra Automática");
            draw_rect(10.0, 10.0, 40.0, 12.0, rgb(20, 30, 50));
            draw_panel(10.0, 160.0, 180.0, 40.0, rgba(8, 12, 24, 96), CYAN);
            draw_progress_bar(18.0, 180.0, 140.0, 10.0, 0.75, GRAY, GREEN);
            show_debug();
        }
    });

    assert_eq!(seen_frames, 3);
    assert!(saw_res_change);
    assert!(free_ram > 20 * 1024);
}

#[test]
fn facade_layers_and_on_layer_sort_and_toggle_cleanly_on_host() {
    ps2::__rt::run_headless_frames(AppConfig::default(), 2, || {
        enable_layers(true);
        assert!(layers_enabled());

        let actor = spawn_cube([0.0, 0.0, 0.0], 1.0);
        let prop = spawn_colored_cube([2.0, 0.0, 0.0], 1.0, CYAN);
        set_entity_layer(actor, Layer::Actors);
        set_entity_layer(prop, Layer::World3d);
        assert_eq!(entity_layer(actor), Layer::Actors);
        assert_eq!(entity_layer(prop), Layer::World3d);

        set_collision_mask(actor, Layer::World3d.bit());
        set_collision_mask(prop, Layer::Actors.bit());
        assert!(entities_collide_layers(actor, prop));

        set_collision_mask(actor, Layer::Effects.bit());
        assert!(!entities_collide_layers(actor, prop));

        while next_frame() {
            set_layer(Layer::HudMid);
            on_layer(Layer::Background, || {
                assert_eq!(current_layer(), Layer::Background);
                draw_rect(0.0, 0.0, 640.0, 448.0, rgb(12, 18, 32));
            });
            assert_eq!(current_layer(), Layer::HudMid);

            on_layer(Layer::HudFront, || {
                text_center!(320, 40, YELLOW, "Camada Frontal");
            });

            set_layer_visible(Layer::Effects, false);
            assert!(!is_layer_visible(Layer::Effects));
            draw_scene();
            show_debug();
        }
    });
}
