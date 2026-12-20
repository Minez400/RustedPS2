use ps2_engine::camera::Camera;
use ps2_engine::debug3d::Debug3dQueue;
use ps2_engine::ecs::{MeshComponent, World};
use ps2_engine::follow_camera::FollowCamera;
use ps2_engine::material::{patch_tex0_tfx, FogConfig, Material, ShadowMode, ShadowPlaneConfig};
use ps2_engine::physics::{move_and_slide, raycast_world, Collider};
use ps2_engine::primitives3d::{for_each_primitive_tri, PrimitiveKind};
use ps2_engine::synth::{SynthEngine, SynthPreset};
use ps2_engine::ui::UiContext;
use ps2_engine::ui_widgets::{UiEvent, UiItem, UiMenu};
use ps2_engine::world_renderer::{render_world_3d_ex, RenderStats, WorldPassDesc};
use ps2_formats::{PixelStorageMode, Rgba32};
use ps2_gs::tex_regs::TexFunction;
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{encode_fogcol, encode_xyzf2, encode_zbuf, GsPrimConfig, GsPrimType, GsReg};
use ps2_io::pad::{PadButtons, PadState};
use ps2_vu::math::Vec4;

#[test]
fn fog_polarity_and_gs_encoders_match_hardware_spec() {
    assert_eq!(encode_fogcol(0x12, 0x34, 0x56), 0x0056_3412);
    let xyzf = encode_xyzf2(0x1000, 0x2000, 0x0012_3456, 0xAB);
    assert_eq!(xyzf & 0xFFFF, 0x1000);
    assert_eq!((xyzf >> 16) & 0xFFFF, 0x2000);
    assert_eq!((xyzf >> 32) & 0x00FF_FFFF, 0x0012_3456);
    assert_eq!((xyzf >> 56) & 0xFF, 0xAB);

    let prim = GsPrimConfig {
        fog: true,
        ..GsPrimConfig::gouraud(GsPrimType::Triangle)
    };
    assert_ne!(prim.encode() & (1 << 5), 0);

    // PS2 GS fog polarity: 255 = near (no fog), 0 = far (full FOGCOL).
    let fog = FogConfig {
        enabled: true,
        color: Rgba32::new(10, 20, 40, 0x80),
        start: 10.0,
        end: 30.0,
    };
    assert_eq!(fog.factor_u8(5.0), 255);
    assert_eq!(fog.factor_u8(10.0), 255);
    assert!((fog.factor_u8(20.0) as i32 - 128).abs() <= 1);
    assert_eq!(fog.factor_u8(30.0), 0);
    assert_eq!(fog.factor_u8(50.0), 0);

    // Degenerate range must not divide by zero or produce NaN.
    let degen = FogConfig {
        enabled: true,
        color: Rgba32::BLACK,
        start: 10.0,
        end: 10.0,
    };
    assert_eq!(degen.factor_u8(9.0), 255);
    assert_eq!(degen.factor_u8(11.0), 0);
}

#[test]
fn primitives_scale_xyz_and_tex_function_patch_work() {
    let base_tex0 = 0xFFFF_FFFF_FFFF_FFFFu64;
    assert_eq!((patch_tex0_tfx(base_tex0, TexFunction::Modulate) >> 35) & 3, 0);
    assert_eq!((patch_tex0_tfx(base_tex0, TexFunction::Decal) >> 35) & 3, 1);
    assert_eq!((patch_tex0_tfx(base_tex0, TexFunction::Highlight) >> 35) & 3, 2);
    assert_eq!((patch_tex0_tfx(base_tex0, TexFunction::Highlight2) >> 35) & 3, 3);

    let mut plane_tris = 0usize;
    for_each_primitive_tri(PrimitiveKind::Plane, |_, n, _| {
        plane_tris += 1;
        assert_eq!(n, [0.0, 1.0, 0.0]);
    });
    assert_eq!(plane_tris, 2);

    let mut cyl_tris = 0usize;
    for_each_primitive_tri(PrimitiveKind::DEFAULT_CYLINDER, |_, _, _| cyl_tris += 1);
    assert_eq!(cyl_tris, 12 * 4);

    let mut sph_tris = 0usize;
    for_each_primitive_tri(PrimitiveKind::DEFAULT_SPHERE, |_, _, _| sph_tris += 1);
    assert!(sph_tris > 60);

    let mut w = World::<8>::new();
    let id = w
        .spawn(Vec4::point(0.0, 0.0, 0.0), [0.0; 3], 1.0, 1.0, None)
        .unwrap();
    w.set_scale_xyz(id, [2.0, 5.0, 0.5]);
    assert_eq!(w.scale_xyz(id), Some([2.0, 5.0, 0.5]));
    let bs = w.bounding_sphere(id).unwrap();
    assert!((bs.radius - 5.0).abs() < 1e-4);
}

#[test]
fn autosort_and_shadows_restore_zmsk_zero_and_count_render_stats() {
    let mut world = World::<16>::new();
    world.fog = FogConfig {
        enabled: true,
        color: Rgba32::new(10, 16, 30, 0x80),
        start: 5.0,
        end: 25.0,
    };
    world.shadow_plane = ShadowPlaneConfig {
        enabled: true,
        ground_y: 0.0,
        opacity: 0.5,
        mode: ShadowMode::Alpha,
        light_dir: [0.2, -1.0, 0.2],
    };

    let solid = world
        .spawn(
            Vec4::point(0.0, 1.0, 0.0),
            [0.0; 3],
            1.0,
            1.75,
            Some(MeshComponent {
                mesh_hash: 1,
                tex_hash: 0,
                tint: Rgba32::WHITE,
                visible: true,
            }),
        )
        .unwrap();
    world.set_material(solid, Material::Solid);
    world.set_cast_shadow(solid, true);

    let glass_near = world
        .spawn(
            Vec4::point(0.0, 1.0, 1.5),
            [0.0; 3],
            0.8,
            1.75,
            Some(MeshComponent {
                mesh_hash: 2,
                tex_hash: 0,
                tint: Rgba32::new(80, 200, 255, 0x40),
                visible: true,
            }),
        )
        .unwrap();
    world.set_material(glass_near, Material::Emissive);

    let _culled = world
        .spawn(
            Vec4::point(0.0, 0.0, 50.0), // behind camera
            [0.0; 3],
            1.0,
            1.75,
            Some(MeshComponent {
                mesh_hash: 3,
                tex_hash: 0,
                tint: Rgba32::WHITE,
                visible: true,
            }),
        )
        .unwrap();

    let cam = Camera::new(Vec4::point(0.0, 1.5, 6.0), Vec4::point(0.0, 1.0, 0.0), 640.0 / 448.0);
    let ui = UiContext::new(640.0, 448.0);
    let mut pkt = GifPacket::<2048>::new();
    let mut stats = RenderStats::default();
    let pass = WorldPassDesc {
        screen_w: 640.0,
        screen_h: 448.0,
        default_tex0: 0,
        zbp: 0x130,
        zb_psm: PixelStorageMode::Psmz16s,
        bilinear: true,
    };

    render_world_3d_ex(&mut pkt, &world, &cam, &ui, pass, None, &mut stats, |_| 0, |_| {});
    assert!(stats.draw_calls >= 3); // solid + shadow + translucent
    assert!(stats.triangles > 0);
    assert_eq!(stats.entities_culled, 1);

    // Verify the final ZBUF_1 register write in the GIF packet has ZMSK=0 restored!
    let expected_restore = encode_zbuf(pass.zbp, pass.zb_psm, false);
    let mut last_zbuf = None;
    for qw in pkt.finish_eop().iter().skip(1) {
        if (qw.hi() & 0xFF) == u64::from(GsReg::Zbuf1 as u8) {
            last_zbuf = Some(qw.lo());
        }
    }
    assert_eq!(last_zbuf, Some(expected_restore));

    // Verify camera projection center & behind-near behavior.
    let proj = cam.project_point([0.0, 1.0, 0.0], 640.0, 448.0).unwrap();
    assert!((proj[0] - 320.0).abs() < 2.0);
    assert!(cam.project_point([0.0, 1.0, 20.0], 640.0, 448.0).is_none());
}

#[test]
fn physics_move_and_slide_triggers_and_raycast_work() {
    let mut world = World::<16>::new();
    let floor = world
        .spawn(Vec4::point(0.0, -0.5, 0.0), [0.0; 3], 1.0, 1.0, None)
        .unwrap();
    world.set_collider(floor, Collider::solid([10.0, 0.5, 10.0]));

    let wall = world
        .spawn(Vec4::point(2.5, 1.0, 0.0), [0.0; 3], 1.0, 1.0, None)
        .unwrap();
    world.set_collider(wall, Collider::solid([0.5, 2.0, 5.0]));

    let coin = world
        .spawn(Vec4::point(1.2, 0.5, 0.0), [0.0; 3], 1.0, 1.0, None)
        .unwrap();
    world.set_collider(coin, Collider::trigger([0.4, 0.4, 0.4]));

    let player = world
        .spawn(Vec4::point(0.5, 0.6, 0.0), [0.0; 3], 1.0, 1.0, None)
        .unwrap();
    world.set_collider(player, Collider::solid([0.4, 0.5, 0.4]));

    // Move right into wall, forward along Z, and downward onto floor (passing through trigger).
    let res = move_and_slide(&mut world, player, [3.0, -0.5, 1.25]);
    assert!(res.hit_x);
    assert!(res.hit_y);
    assert!(res.grounded);
    assert!(!res.hit_z);
    assert!((res.pos[2] - 1.25).abs() < 1e-3);
    assert!(res.pos[0] < 2.0);

    // Move onto coin trigger without being blocked.
    world.set_position(player, Vec4::point(0.5, 0.5, 0.0));
    let trig = move_and_slide(&mut world, player, [0.7, 0.0, 0.0]);
    assert!(!trig.hit_x);
    assert_eq!(trig.triggers[0], Some(coin));

    // Raycast hits wall at x = 2.0 (distance ~1.5 from x = 0.5) and ignores player.
    let hit = raycast_world(&world, [0.5, 1.0, 0.0], [1.0, 0.0, 0.0], 10.0, 0xFF, Some(player))
        .expect("ray must hit wall");
    assert_eq!(hit.entity, wall);
    assert!((hit.distance - 1.5).abs() < 0.02);
    assert_eq!(hit.normal, [-1.0, 0.0, 0.0]);
}

#[test]
fn follow_camera_wall_avoidance_debug3d_ui_menu_and_synth_work() {
    let mut world = World::<8>::new();
    let wall = world
        .spawn(Vec4::point(0.0, 1.5, 2.5), [0.0; 3], 1.0, 1.0, None)
        .unwrap();
    world.set_collider(wall, Collider::solid([5.0, 3.0, 0.25]));

    let mut cam = Camera::new(Vec4::point(0.0, 2.0, 6.0), Vec4::point(0.0, 1.0, 0.0), 1.33);
    let mut follow = FollowCamera::new([0.0, 1.5, 5.0]).with_damping(20.0, 20.0);
    follow.snap([0.0, 0.0, 0.0], 0.0);
    for _ in 0..10 {
        follow.step(&world, &mut cam, [0.0, 0.0, 0.0], 0.0, 0.05, true, None);
    }
    assert!(cam.position.z < 2.5, "camera must pull in front of solid wall");

    let mut dbg = Debug3dQueue::<16>::new();
    dbg.push_box([0.0; 3], [1.0; 3], Rgba32::WHITE);
    assert_eq!(dbg.len(), 12);
    // Overflow must never panic.
    dbg.push_box([0.0; 3], [2.0; 3], Rgba32::WHITE);
    assert_eq!(dbg.len(), 16);

    let mut menu = UiMenu::new([
        UiItem::action("PLAY"),
        UiItem::slider("VOL", 50, 0, 100, 10),
        UiItem::selector("THEME", 0, &["A", "B"]),
        UiItem::toggle("SFX", true),
    ])
    .with_max_visible(2);
    let mut pad = PadState::default();
    pad.update_synthetic(PadButtons::DOWN, [128, 128], [128, 128]);
    assert_eq!(menu.update(&pad, 0.016), UiEvent::Moved(1));
    pad.update_synthetic(PadButtons::RIGHT, [128, 128], [128, 128]);
    assert_eq!(menu.update(&pad, 0.016), UiEvent::Changed { index: 1, value: 60 });

    let mut synth = SynthEngine::new();
    synth.play_preset(SynthPreset::Jump);
    let mut pcm = [0u8; 256];
    synth.synthesize_chunk(&mut pcm, 64);
    assert!(pcm.iter().any(|&b| b != 0));
    synth.set_muted(true);
    synth.synthesize_chunk(&mut pcm, 64);
    assert!(pcm.iter().all(|&b| b == 0));
}
