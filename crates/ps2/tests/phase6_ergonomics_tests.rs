use ps2::mc::{clear_host_saves, SaveBackend, SaveError, SaveSlot, SaveSlotStatus};
use ps2::prelude::*;
use ps2::sound::{Sfx, Sound};

#[test]
fn gs_modulate_tint_is_neutral_1x_by_default_and_overbright_opt_in() {
    // Standard WHITE (255,255,255) converts to GS neutral 1.0x (128,128,128).
    let neutral = SpriteParams::at(0.0, 0.0).effective_gs_tint();
    assert_eq!(neutral.r, 128);
    assert_eq!(neutral.g, 128);
    assert_eq!(neutral.b, 128);
    assert_eq!(neutral.a, 0x80);

    // Explicit overbright_tint preserves raw GS 255 (2.0x brightness).
    let overbright = SpriteParams::at(0.0, 0.0)
        .overbright_tint(WHITE)
        .effective_gs_tint();
    assert_eq!(overbright.r, 255);
    assert_eq!(overbright.g, 255);
    assert_eq!(overbright.b, 255);

    // UiTheme::DEFAULT GRAY vs WHITE are now genuinely distinct after GS modulation!
    assert_ne!(GRAY.to_tint().r, WHITE.to_tint().r);
    assert!(GRAY.to_tint().r < WHITE.to_tint().r);

    // rgba8 converts standard 0..=255 alpha into GS 0..=128 scale cleanly.
    assert_eq!(rgba8(200, 100, 50, 255).a, 0x80);
    assert_eq!(rgba8(200, 100, 50, 0).a, 0);
    assert!((i32::from(rgba8(200, 100, 50, 128).a) - 0x40).abs() <= 1);
}

#[test]
fn embedded_irx_macros_are_16_byte_aligned_and_resolve_audio_and_core_bundles() {
    let audio: Option<&'static [u8]> = embed_audio_irx!();
    assert!(audio.is_some(), "bundled rps2-audio.irx must be embedded");
    let audio_bytes = audio.unwrap();
    assert_eq!(
        (audio_bytes.as_ptr() as usize) % 16,
        0,
        "embed_audio_irx! must be 16-byte DMA aligned"
    );

    let core = embed_core_irx!();
    for (name, opt) in [
        ("rps2-core", core.rps2_core),
        ("rps2-audio", core.rps2_audio),
        ("rps2-dev9", core.rps2_dev9),
        ("rps2-smap", core.rps2_smap),
        ("rps2-ips", core.rps2_ips),
        ("rps2-ata", core.rps2_ata),
        ("rps2-usb", core.rps2_usb),
    ] {
        let blob = opt.unwrap_or_else(|| panic!("{name}.irx must be embedded"));
        assert_eq!(
            (blob.as_ptr() as usize) % 16,
            0,
            "{name}.irx must be 16-byte aligned"
        );
    }

    let net = embed_native_net_irx!();
    for blob in [net.rps2_dev9, net.rps2_smap].into_iter().flatten() {
        assert_eq!((blob.as_ptr() as usize) % 16, 0);
    }
}

#[test]
fn save_slot_host_memory_backend_roundtrips_and_reports_diagnostics() {
    clear_host_saves();
    assert_eq!(
        SaveSlot::diagnose(),
        (SaveSlotStatus::HostMemory, SaveSlotStatus::HostMemory)
    );
    assert_eq!(probe_mc_status(ps2::mc::McPort::SLOT0), SaveSlotStatus::HostMemory);

    let slot = SaveSlot::new("PHASE6_SLOT")
        .title("RustedPS2", "Unit Test")
        .icon_color([64, 180, 255, 255]);

    let mut out = [0u8; 64];
    assert_eq!(slot.load(1, &mut out), Err(SaveError::NotFound));

    let payload = b"score=9999;stage=4";
    assert_eq!(slot.save(2, payload), Ok(SaveBackend::Host));

    // Exact version mismatch must not clobber `out`
    assert_eq!(
        slot.load(1, &mut out),
        Err(SaveError::VersionMismatch {
            expected: 1,
            found: 2
        })
    );

    let (len, backend) = slot.load(2, &mut out).expect("host save roundtrip");
    assert_eq!(backend, SaveBackend::Host);
    assert_eq!(&out[..len], payload);

    let (ver, any_len, any_backend) = slot.load_any(&mut out).expect("load_any");
    assert_eq!((ver, any_len, any_backend), (2, payload.len(), SaveBackend::Host));

    assert!(slot.remove_host());
    assert_eq!(slot.load(2, &mut out), Err(SaveError::NotFound));
}

#[test]
fn repeat_nav_utf8_clipping_and_ini_config_work_zero_alloc() {
    let mut nav = RepeatNav::with_timings(0.30, 0.10);
    // Initial press fires immediately
    assert_eq!(nav.update(false, false, false, true, 0.016), (0, 1));
    // Below initial delay -> no repeat
    assert_eq!(nav.update(false, false, false, true, 0.20), (0, 0));
    // Crosses 0.30s -> fires first repeat
    assert_eq!(nav.update(false, false, false, true, 0.12), (0, 1));
    // Crosses 0.10s repeat interval -> fires second repeat
    assert_eq!(nav.update(false, false, false, true, 0.10), (0, 1));
    // Release resets state
    assert_eq!(nav.update(false, false, false, false, 0.016), (0, 0));
    // NaN dt must never poison timer
    assert_eq!(nav.update(true, false, false, false, f32::NAN), (-1, 0));
    assert_eq!(nav.update(true, false, false, false, f32::NAN), (0, 0));

    // UTF-8 safe prefix & suffix clipping on multi-byte PT-BR strings
    assert_eq!(clip_utf8_prefix("Olá, Ação!", 6), "Olá, A");
    assert_eq!(clip_utf8_suffix("mass:/jogos/ação.elf", 8), "ação.elf");
    assert_eq!(clip_utf8_prefix("abc", 10), "abc");
    assert_eq!(clip_utf8_suffix("abc", 0), "");

    // Generic zero-alloc INI parser
    let src = "\u{FEFF}# Global\ntitle = RustedPS2\n[video]\nwidth = 640\nfullscreen = yes\n[audio]\nmuted = off\n";
    let ini = IniConfig::<16>::parse(src);
    assert_eq!(ini.get("", "title"), Some("RustedPS2"));
    assert_eq!(ini.get_i32("video", "WIDTH"), Some(640));
    assert_eq!(ini.get_bool("video", "fullscreen"), Some(true));
    assert_eq!(ini.get_bool("audio", "muted"), Some(false));
    assert_eq!(ini.get("audio", "missing"), None);
}

#[test]
fn screen_helpers_uv_rect_draw_batch_entity_layers_and_sound_pcm_work() {
    ps2::__rt::run_headless_frames(AppConfig::default().dither(false), 1, || {
        while next_frame() {
            assert_eq!(screen_size_f32(), (640.0, 448.0));
            assert_eq!(screen_rect(), Rect::new(0.0, 0.0, 640.0, 448.0));
            assert_eq!(screen_center(), [320.0, 224.0]);

            // Entity builder & EntityEdit accept Layer + collision_mask cleanly
            let e = Entity::cube([0.0, 1.0, 0.0], 0.5)
                .layer(Layer::Actors)
                .collision_mask(Layer::World3d.bit())
                .spawn();
            assert_eq!(entity_layer(e), Layer::Actors);
            e.update(|ed| {
                ed.layer(Layer::Effects).collision_mask(Layer::Actors.bit());
            });
            assert_eq!(entity_layer(e), Layer::Effects);

            // UvRect + full Sprite builder + DrawBatch extended methods (single lock, zero re-entrancy panic)
            let uv = UvRect::from_xywh(16, 32, 48, 24);
            assert_eq!(uv.to_bounds(), [16, 32, 64, 56]);
            let tex = TextureHandle::INVALID;

            Draw::batch(|b| {
                b.scissor(0, 0, 640, 448)
                    .atlas(tex, [0, 0, 32, 32], 10.0, 10.0, 32.0, 32.0, WHITE)
                    .atlas_uv(tex, uv, 50.0, 10.0, 48.0, 24.0, CYAN)
                    .sprite_region(tex, [0, 0, 16, 16], 100.0, 10.0)
                    .sprite_rotated(
                        tex,
                        140.0,
                        10.0,
                        32.0,
                        32.0,
                        0.5,
                        YELLOW,
                        TexFilter::Linear,
                        BlendMode::Alpha,
                    )
                    .nine_slice(tex, 180.0, 10.0, 64.0, 48.0, 8.0)
                    .text(20.0, 80.0, WHITE, "Batch text")
                    .text_scaled(20.0, 96.0, 2.0, CYAN, "Big")
                    .text_center(320.0, 120.0, YELLOW, "Centered")
                    .text_right(620.0, 136.0, GREEN, "Right")
                    .scrollbar(628.0, 20.0, 6.0, 200.0, 2, 10, 40, GRAY, CYAN)
                    .reset_scissor();

                Sprite::atlas_rect(tex, 0, 0, 32, 32)
                    .at(260.0, 20.0)
                    .scale_xy(1.5, 2.0)
                    .rotate(0.25)
                    .filter(TexFilter::Linear)
                    .blend(BlendMode::Additive)
                    .tex_function(TexFunction::Modulate)
                    .overbright_tint(WHITE)
                    .draw_in(b);
            });

            // Text macros + TextStyle::outline
            text_center_shadow!(320.0, 160.0, WHITE, "Center Shadow");
            text_right_shadow!(620.0, 180.0, CYAN, "Right Shadow");
            text_styled!(
                320.0,
                200.0,
                TextStyle::new(YELLOW).center().shadow().outline(BLACK),
                "Outlined + Shadow"
            );

            // Single-lock UiMenu with scroll indicator + custom font setter
            let menu = UiMenu::new([
                UiItem::action("A"),
                UiItem::toggle("B", true),
                UiItem::slider("C", 50, 0, 100, 10),
                UiItem::selector("D", 0, &["LOW", "HIGH"]),
            ])
            .with_max_visible(2)
            .with_font(FontHandle::DEFAULT);
            menu.draw(80.0, 220.0, 260.0);
            draw_scrollbar(344.0, 220.0, 4.0, 64.0, 0, 2, 4, GRAY, CYAN);

            // Unified Sound normalized volume + PCM feed facade
            assert!(Sound::set_master_volume(0.85).is_ok());
            assert_eq!(Sound::feed_pcm(&[0u8; 64]), Ok(64));
            assert_eq!(Sound::pcm_queued(), 0);
            assert!(Sound::pcm_available() >= 64);

            let mut vag = [0u8; 64];
            vag[0..4].copy_from_slice(b"VAGp");
            vag[12..16].copy_from_slice(&16u32.to_be_bytes());
            vag[16..20].copy_from_slice(&22050u32.to_be_bytes());
            let sfx = Sfx::load_vag_bytes(7, &vag).expect("host vag load");
            assert!(sfx.play_normalized(0.75, -0.5).is_ok());
            assert!(sfx.play_on(3, 1.0, 0.25).is_ok());
        }
    });
}
