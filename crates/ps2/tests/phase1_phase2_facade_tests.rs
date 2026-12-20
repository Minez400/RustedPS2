use ps2::mc::{
    decode_save_frame, encode_save_frame, is_valid_slot_id, mc_attr, probe_mc_port, McPort,
    OpenFlags, SaveError,
};
use ps2::raw::io::mc_rpc::sanitize_mc_open_flags;
use ps2::prelude::*;
use ps2::render3d::FollowCamera;
use ps2::screen::RenderTarget;
use ps2::sound::{Synth, SynthPreset};
use ps2::ui::{UiItem, UiMenu};

#[test]
fn save_slot_framing_validates_crc32_version_and_slot_id() {
    assert!(is_valid_slot_id("CUBECLK"));
    assert!(is_valid_slot_id("SLOT_01-A"));
    assert!(!is_valid_slot_id(""));
    assert!(!is_valid_slot_id("../evil"));
    assert!(!is_valid_slot_id("bad/path"));

    let payload = b"ps2-save-payload-12345";
    let mut raw = [0u8; 128];
    let n = encode_save_frame(3, payload, &mut raw).expect("encode");

    let mut out = [0u8; 64];
    let decoded = decode_save_frame(&raw[..n], 3, &mut out).expect("decode");
    assert_eq!(&out[..decoded], payload);

    assert_eq!(
        decode_save_frame(&raw[..n], 4, &mut out),
        Err(SaveError::VersionMismatch {
            expected: 4,
            found: 3
        })
    );

    // Flip 1 bit in payload -> CRC32 must catch corruption.
    raw[n - 1] ^= 0x01;
    assert_eq!(
        decode_save_frame(&raw[..n], 3, &mut out),
        Err(SaveError::CorruptedCrc)
    );

    // MCMAN/XMCMAN open flags must strip unsupported O_TRUNC (0x0400) while preserving CREAT/WRONLY/MKDIR.
    let raw_write = OpenFlags::WRONLY.or(OpenFlags::CREAT).or(OpenFlags::TRUNC).bits();
    let clean = sanitize_mc_open_flags(raw_write);
    assert_eq!(clean, OpenFlags::WRONLY.or(OpenFlags::CREAT).bits());
    assert_eq!(
        sanitize_mc_open_flags(mc_attr::OPEN_MKDIR_FLAG),
        mc_attr::OPEN_MKDIR_FLAG
    );
    assert!(probe_mc_port(McPort::SLOT0).is_none());
}

#[test]
fn facade_exposes_phase1_and_phase2_apis_cohesively() {
    let cfg = AppConfig::default().mount_audio_irx(&[0u8; 16]);
    ps2::__rt::run_headless_frames(cfg, 2, || {
        let floor = spawn_plane([0.0, 0.0, 0.0], [16.0, 16.0], rgb(40, 48, 64));
        let box_id = spawn_box([0.0, 1.0, 0.0], [1.0, 2.0, 1.0], CYAN);
        let cyl = spawn_cylinder([2.0, 1.0, 0.0], 0.4, 2.0, BLUE);
        let sph = spawn_sphere([-2.0, 1.0, 0.0], 0.5, YELLOW);

        set_scale_xyz(box_id, [0.5, 1.5, 0.5]);
        assert_eq!(get_scale_xyz(box_id), Some([0.5, 1.5, 0.5]));
        set_material(sph, Material::Emissive);
        set_tex_function(cyl, TexFunction::Decal);
        set_cast_shadow(box_id, true);
        set_shadow_plane(0.0, 0.45, ShadowMode::Alpha);
        set_fog(rgb(8, 14, 28), 6.0, 28.0);
        set_point_light(1, [0.0, 3.0, 0.0], CYAN, 1.2, 10.0);
        set_auto_sort_transparency(true);
        set_collider(floor, Collider::solid([8.0, 0.1, 8.0]));
        set_collider(box_id, Collider::solid([0.5, 1.0, 0.5]));

        let mut follow = FollowCamera::new([0.0, 2.0, 5.0]);
        let mut menu = UiMenu::new([
            UiItem::action("PLAY"),
            UiItem::toggle("FOG", true),
            UiItem::slider("VOL", 80, 0, 100, 10),
        ]);
        let rt = RenderTarget::alloc(64, 64).expect("offscreen rt");

        assert!(Synth::is_ready());
        Synth::play(SynthPreset::Coin);
        Synth::set_ambient_drone(true, 0.12);

        while next_frame() {
            let slide = move_and_slide(box_id, [0.0, -0.5, 0.0]);
            let _ = raycast_world([0.0, 2.0, 0.0], [0.0, -1.0, 0.0], 10.0, 0xFF);
            follow.update(slide.pos, 0.0, 0.016, true);
            Debug::draw_colliders(true);
            Debug::draw_line_3d([0.0, 0.0, 0.0], [0.0, 3.0, 0.0], GREEN);
            Debug::draw_box_3d([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0], YELLOW);

            rt.render(|| {
                draw_scene();
            });
            draw_scene();
            rt.draw_at(16.0, 16.0, 64.0, 64.0);

            assert!(project_to_screen([0.0, 1.0, 0.0]).is_some());
            set_text_filter(TexFilter::Linear);
            text_right_scaled!(624.0, 18.0, 1.5, YELLOW, "TEST");
            text_outline!(320.0, 40.0, 1.5, WHITE, BLACK, "PS2");
            let _ = menu.update(0, 0.016);
            menu.draw(120.0, 120.0, 240.0);
            let stats = Debug::render_stats();
            assert!(stats.draw_calls > 0);
        }
    });
}
