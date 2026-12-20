use ps2::prelude::*;

#[ps2::main(resolution = "640x448", depth = 32)]
fn dummy_macro_entry_compiles() {
    let _ = free_ram_kb();
}

#[ps2::main(resolution = "480p", dither = false, debug_toggle = "triangle")]
fn dummy_never_entry_compiles() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[test]
fn facade_loop_telemetry_resolution_and_text_macro_work_on_host() {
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
            if seen_frames == 3 {
                assert!(
                    elapsed_secs() > 0.0,
                    "elapsed_secs() must advance across frames"
                );
            }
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

#[test]
fn boot_config_applies_resolution_depth_and_flicker_filter() {
    let boot = ps2::__rt::ProjectBootConfig {
        resolution: Res::Ntsc320x224,
        depth: FramebufferDepth::Bit32,
        flicker_filter: false,
        dither: Some(false),
        rpak: None,
        boot_logo: None,
        audio_irx: None,
        clear_color: Some(rgb(12, 24, 48)),
        debug_toggle: Some(Btn::L3),
    };
    ps2::__rt::run_headless_with_boot(boot, 1, || {
        while next_frame() {
            assert_eq!(resolution(), Res::Ntsc320x224);
            assert_eq!(entity_count(), 0);
            let id = spawn_cube([1.5, 2.0, -1.0], 1.25);
            set_entity_layer(id, Layer::Actors);
            assert_eq!(entity_count(), 1);
            assert_eq!(get_pos(id), Some([1.5, 2.0, -1.0]));
            assert_eq!(entity_layer(id), Layer::Actors);
        }
    });

    let boot_16 = ps2::__rt::ProjectBootConfig {
        resolution: Res::Ntsc640x448,
        depth: FramebufferDepth::Bit16,
        flicker_filter: true,
        rpak: None,
        boot_logo: Some(false),
        audio_irx: None,
        ..Default::default()
    };
    ps2::__rt::run_headless_with_boot(boot_16, 1, || {
        while next_frame() {
            ps2::__rt::with_app(|app| {
                assert_eq!(app.resolution(), Res::Ntsc640x448);
                assert!(app.world.lights.lights[0].enabled);
            });
        }
    });
}

#[test]
fn hw_deep_hardware_access_exposes_gs_cpu_timer_memory_and_spu2() {
    ps2::__rt::run_headless_frames(AppConfig::default(), 1, || {
        while next_frame() {
            ps2::hw::gs::set_dither(false);
            let crtc = ps2::hw::gs::crtc_timing(false);
            assert_eq!(crtc.dw, 2559);
            let vram = ps2::hw::gs::vram_usage();
            assert!(vram.free_bytes > 0);
            let layout = ps2::hw::memory::ee_layout();
            assert!(layout.total_ram_bytes >= 32 * 1024 * 1024);
            let _ticks = ps2::hw::cpu::cop0_count();
            let us = ps2::hw::timer::scope_us(|| {
                let _ = ps2::hw::spu2::free_bytes();
            });
            assert!(us < 10_000_000);
        }
    });
}

#[test]
fn resolution_switching_across_curated_modes_keeps_vram_healthy() {
    let curated = [
        Res::Ntsc640x448,
        Res::Ntsc640x448Progressive,
        Res::Dtv480p640x480,
        Res::Dtv480p720x480,
        Res::Dtv720p,
        Res::Dtv1080i,
        Res::Pal640x512,
        Res::Vga640x480,
    ];
    ps2::__rt::run_headless_frames(AppConfig::default(), 1, || {
        while next_frame() {
            for res in curated {
                let rep = try_set_resolution(res).expect("curated resolution fits in 4 MB VRAM");
                assert_eq!(rep.resolution, res);
                assert_eq!(screen_size(), res.dimensions());
                assert!(compact_vram());
                assert!(
                    free_vram_kb() > 0,
                    "free VRAM must remain positive in {res:?}"
                );
            }
        }
    });
}

#[test]
fn crash_handler_install_is_idempotent_on_host() {
    ps2::__rt::install_crash_handlers();
    ps2::__rt::install_crash_handlers();
    let _fn_ptr: fn(&str, &str) -> ! = ps2::debug::Debug::trigger_panic;
}

#[test]
fn fluent_entity_lights_draw_batch_rgba_rect_save_and_synth_work() {
    // Pure value-type helpers (Rgba32, Rect, StackStr, SaveSlot framing)
    let c = rgb(200, 100, 50);
    assert_eq!(c.with_alpha(0xFF).a, 0x80);
    assert_eq!(c.with_alpha_f32(0.5).a, 0x40);
    assert_eq!(c.to_tint(), tint_rgb(200, 100, 50));
    assert_eq!(c.lerp(BLACK, 1.0), BLACK);
    assert_eq!(c.scale_rgb(0.5).r, 100);
    assert!(c.brighten(0.5).r > c.r);
    assert!((c.to_rgb_f32()[0] - 200.0 / 255.0).abs() < 1e-4);

    let r = Rect::new(10.0, 20.0, 200.0, 100.0);
    assert_eq!(r.right(), 210.0);
    assert_eq!(r.bottom(), 120.0);
    assert_eq!(r.center(), [110.0, 70.0]);
    let centered = Rect::centered_in(r, 40.0, 20.0);
    assert_eq!(centered, Rect::new(90.0, 60.0, 40.0, 20.0));
    let (top, rest) = r.split_top(30.0);
    assert_eq!(top.h, 30.0);
    assert_eq!(rest.h, 70.0);
    let (upper, bot) = r.split_bottom(25.0);
    assert_eq!(upper.h, 75.0);
    assert_eq!(bot.y, 95.0);

    let mut s = StackStr::<32>::new();
    s.set("PS2 OK");
    assert_eq!(&*s, "PS2 OK");
    assert_eq!(fmt_time_mmss(125.9).as_str(), "02:05");
    assert_eq!(fmt_time_tenths(61.4).as_str(), "01:01.4");

    let mut raw = [0u8; 64];
    let n = ps2::mc::encode_save_frame(2, b"ABCD", &mut raw).expect("encode save");
    let mut out = [0u8; 16];
    let (ver, plen) = ps2::mc::decode_save_frame_any(&raw[..n], &mut out).expect("decode_any");
    assert_eq!(ver, 2);
    assert_eq!(&out[..plen], b"ABCD");
    let _slot = SaveSlot::new("BASCUS-99100TEST")
        .title("Test", "PS2")
        .icon_color([64, 192, 255, 255]);

    ps2::__rt::run_headless_frames(AppConfig::default(), 1, || {
        while next_frame() {
            // World<128> capacity (>64 entities!) + fluent Entity builder + EntityExt single-lock update
            let hero = Entity::box_mesh([1.0, 2.0, 3.0], [2.0, 4.0, 2.0])
                .tint(CYAN)
                .cast_shadow(true)
                .collider(Collider::solid_box([2.0, 4.0, 2.0]))
                .spawn();
            assert!(hero.is_valid() && hero.is_alive());
            hero.update(|e| {
                e.pos([4.0, 5.0, 6.0])
                    .rot([0.1, 0.2, 0.3])
                    .scale_xyz([1.0, 2.0, 1.0])
                    .tint(YELLOW);
            });
            assert_eq!(hero.pos(), Some([4.0, 5.0, 6.0]));

            for i in 0..80 {
                let id = Entity::cube([i as f32, 0.0, 0.0], 0.5).spawn();
                assert!(id.is_valid());
            }
            assert_eq!(entity_count(), 81);

            let lights = LightSystem::new([0.2, 0.2, 0.25])
                .with_light(
                    0,
                    LightSlot::directional([0.3, 0.8, 0.2], WHITE, 0.9)
                        .with_specular(WHITE, 0.3, 24.0),
                )
                .with_light(1, LightSlot::point([0.0, 3.0, 0.0], CYAN, 0.7, 10.0));
            set_light_system(lights);
            set_fog_config(FogConfig::new(rgb(8, 16, 32), 10.0, 40.0));
            set_shadows(ShadowPlaneConfig::new(0.0).opacity(0.4).mode(ShadowMode::Alpha));
            set_camera([0.0, 4.0, 8.0], [0.0, 0.0, 0.0]);
            set_camera_fov(65.0);
            assert_eq!(camera_pos(), [0.0, 4.0, 8.0]);
            assert_eq!(camera_target(), [0.0, 0.0, 0.0]);

            draw_scene();
            Draw::batch(|d| {
                d.rect_of(r, rgba(8, 16, 32, 0x60))
                    .panel(12.0, 12.0, 100.0, 40.0, BLACK, CYAN)
                    .circle(320.0, 224.0, 16.0, YELLOW, true);
            });
            text_styled!(
                320.0,
                40.0,
                TextStyle::new(CYAN).scale(1.5).center().shadow(),
                "COUNT: {}",
                entity_count()
            );

            let p = pad(0);
            assert_eq!(p.axis_buttons(Btn::Left, Btn::Right), 0.0);
            assert!(!p.nav_just_pressed(Btn::Up));
            assert_eq!(p.left_stick_vec2(), Vec2::ZERO);
            assert_eq!(p.right_stick_vec2(), Vec2::ZERO);
            assert_eq!(p.move_vec2(), Vec2::ZERO);

            let mut menu = UiMenu::new([
                UiItem::toggle("Fog", true),
                UiItem::slider("Vol", 80, 0, 100, 10),
                UiItem::selector("Mode", 0, &["A", "B"]),
            ])
            .with_theme(UiTheme::DEFAULT);
            menu.set_toggle(0, false);
            menu.set_slider(1, 50);
            menu.set_selector(2, 1);
            menu.set_selected(2);
            assert_eq!(menu.value_i32(0), 0);
            assert_eq!(menu.value_i32(1), 50);
            assert_eq!(menu.value_i32(2), 1);
            assert_eq!(menu.selected(), 2);
            assert_eq!(menu.update_p0(), UiEvent::None);
            menu.draw(40.0, 40.0, 260.0);

            Synth::set_drone_chord([146.83, 220.0, 329.63]);
            Synth::play_voice(440.0, 120.0, 0.2, 8.0, 0.0, 0.3);
            Synth::set_muted(true);
            assert!(Synth::is_muted());
            assert!(hero.despawn());
        }
    });
}
