use ps2_engine::camera::Camera;
use ps2_engine::collision::{Aabb, BoundingSphere, BvhTree, Ray};
use ps2_engine::ecs::{MeshComponent, World};
use ps2_engine::font::{bake_swizzled_font_atlas, glyph_pixel, FONT_ATLAS_H, FONT_ATLAS_W};
use ps2_engine::light::LightRig;
use ps2_engine::ui::{encode_uv, MenuAction, MenuState, Rect, UiContext};
use ps2_formats::{fnv1a_64, Ps2SceneEntity, Ps2SceneHeader, Ps2SceneLight, Rgba32};
use ps2_gs::swizzle::unswizzle_psmct32_to_psmt8;
use ps2_hal::gif::GifPacket;
use ps2_io::pad::{PadButtons, PadState};
use ps2_vu::math::Vec4;

#[test]
fn soa_world_manages_generational_entities_and_loads_binary_ps2scene() {
    let mut world = World::<16>::new();
    let e0 = world
        .spawn(
            Vec4::point(1.0, 2.0, -3.0),
            [0.0, 0.5, 0.0],
            1.0,
            1.5,
            Some(MeshComponent {
                mesh_hash: fnv1a_64("cube.ps2mesh"),
                tex_hash: fnv1a_64("tex.ps2tex"),
                tint: Rgba32::WHITE,
                visible: true,
            }),
        )
        .expect("spawn e0");
    assert_eq!(world.alive_count(), 1);
    assert!(world.is_alive(e0));
    assert!(world.model_matrix(e0).is_some());

    // Despawn and respawn in slot 0 -> old EntityId must be invalidated via generation bump
    assert!(world.despawn(e0));
    assert!(!world.is_alive(e0));
    let e1 = world
        .spawn(Vec4::point(0.0, 0.0, 0.0), [0.0; 3], 2.0, 1.0, None)
        .expect("respawn");
    assert_eq!(e1.index, e0.index);
    assert_ne!(e1.generation, e0.generation);
    assert!(!world.is_alive(e0));
    assert!(world.is_alive(e1));

    // Build a binary .ps2scene buffer and hydrate World directly
    let header = Ps2SceneHeader::new(2, 1, Rgba32::new(8, 12, 24, 0x80), [0.2, 0.2, 0.25]);
    let ent_a = Ps2SceneEntity {
        id: 1,
        flags: 1,
        mesh_hash: fnv1a_64("a.ps2mesh"),
        tex_hash: 0,
        tint: Rgba32::WHITE,
        pad0: 0,
        position: [-2.0, 0.0, -5.0],
        rot_x: 0.0,
        rot_y: 0.0,
        rot_z: 0.0,
        scale_uniform: 1.0,
        bounding_radius: 1.0,
    };
    let ent_b = Ps2SceneEntity {
        id: 2,
        flags: 1,
        mesh_hash: fnv1a_64("b.ps2mesh"),
        tex_hash: 0,
        tint: Rgba32::new(255, 128, 64, 0x80),
        pad0: 0,
        position: [2.0, 0.5, -5.0],
        rot_x: 0.1,
        rot_y: 0.2,
        rot_z: 0.0,
        scale_uniform: 1.5,
        bounding_radius: 1.2,
    };
    let light = Ps2SceneLight::new([0.0, 1.0, 0.5], 0.9, Rgba32::WHITE);

    let mut blob = Vec::new();
    blob.extend_from_slice(&header.to_le_bytes());
    blob.extend_from_slice(&ent_a.to_le_bytes());
    blob.extend_from_slice(&ent_b.to_le_bytes());
    blob.extend_from_slice(&light.to_le_bytes());

    let loaded = world.load_scene_bytes(&blob).expect("load scene");
    assert_eq!(loaded, 2);
    assert_eq!(world.alive_count(), 2);
    assert_eq!(world.clear_color, Rgba32::new(8, 12, 24, 0x80));

    let mut visible_count = 0;
    world.for_each_renderable(|_, _, _, _| visible_count += 1);
    assert_eq!(visible_count, 2);
}

#[test]
fn camera_look_at_frustum_and_bvh_collision_queries_work_accurately() {
    let cam = Camera::new(
        Vec4::point(0.0, 2.0, 6.0),
        Vec4::point(0.0, 0.0, 0.0),
        640.0 / 448.0,
    );
    let frustum = cam.frustum();
    assert!(frustum.intersects_sphere(Vec4::point(0.0, 0.0, 0.0), 1.0));
    assert!(!frustum.intersects_sphere(Vec4::point(0.0, 0.0, 40.0), 1.0));

    let mut items = [
        (10u32, Aabb::new([-5.0, -1.0, -1.0], [-3.0, 1.0, 1.0])),
        (20u32, Aabb::new([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0])),
        (30u32, Aabb::new([3.0, -1.0, -1.0], [5.0, 1.0, 1.0])),
    ];
    let mut bvh = BvhTree::<16>::new();
    bvh.rebuild(&mut items);

    let mut hits = [0u32; 4];
    let n = bvh.query_sphere(BoundingSphere::new(Vec4::point(0.2, 0.0, 0.0), 0.5), &mut hits);
    assert_eq!(n, 1);
    assert_eq!(hits[0], 20);

    let ray = Ray::new(Vec4::point(-10.0, 0.0, 0.0), Vec4::dir(1.0, 0.0, 0.0));
    let (hit_id, dist) = bvh.raycast(ray).expect("ray hits leftmost box");
    assert_eq!(hit_id, 10);
    assert!((dist - 5.0).abs() < 1e-4);
}

#[test]
fn font_atlas_bakes_swizzled_glyphs_and_ui_kit_handles_panels_text_and_dpad_menus() {
    assert!(glyph_pixel(b'A', 2, 0));
    assert!(glyph_pixel(b'a', 2, 0)); // automatic uppercase fold
    assert!(!glyph_pixel(b' ', 2, 3));

    let mut swizzled = [0u8; FONT_ATLAS_W * FONT_ATLAS_H];
    let mut clut = [0u32; 256];
    bake_swizzled_font_atlas(&mut swizzled, &mut clut);
    assert_eq!(clut[0], 0x0000_0000);
    assert_eq!(clut[1], 0x80FF_FFFF);

    let mut unswizzled = [0u8; FONT_ATLAS_W * FONT_ATLAS_H];
    unswizzle_psmct32_to_psmt8(&swizzled, &mut unswizzled, FONT_ATLAS_W, FONT_ATLAS_H);
    // 'A' is glyph 33 (row 2, col 1 -> x=8, y=16); pixel (2, 0) inside cell should be index 1
    assert_eq!(unswizzled[16 * FONT_ATLAS_W + (8 + 2)], 1);

    // Emit panel, progress bar, and text into a GifPacket and verify non-empty valid A+D stream
    let ui = UiContext::new(640.0, 448.0);
    let mut pkt = GifPacket::<128>::new();
    ui.begin_overlay(&mut pkt);
    ui.draw_panel(
        &mut pkt,
        Rect::new(16.0, 16.0, 240.0, 56.0),
        Rgba32::new(8, 12, 24, 0x60),
        Rgba32::new(90, 180, 255, 0x80),
    );
    ui.draw_progress_bar(
        &mut pkt,
        Rect::new(24.0, 48.0, 200.0, 12.0),
        0.5,
        Rgba32::new(20, 20, 30, 0x80),
        Rgba32::new(64, 240, 120, 0x80),
    );
    ui.draw_text(&mut pkt, 0, [24.0, 24.0], 1.0, Rgba32::WHITE, "PS2 OK");
    let slice = pkt.finish_eop();
    assert!(slice.len() > 40);
    assert_eq!(encode_uv(8, 16), (8u64 << 4) | ((16u64 << 4) << 16));

    // Menu D-Pad navigation + wrap-around + lighting sanity
    let mut menu = MenuState::new(3);
    let mut pad = PadState::new();
    pad.update_synthetic(PadButtons::UP, [128, 128], [128, 128]);
    assert_eq!(menu.update(&pad), MenuAction::Moved(2));
    pad.update_synthetic(PadButtons::CROSS, [128, 128], [128, 128]);
    assert_eq!(menu.update(&pad), MenuAction::Confirmed(2));

    let rig = LightRig::default_studio();
    let lit = rig.shade_gouraud(Vec4::dir(0.0, 1.0, 0.0), Rgba32::WHITE);
    assert!(lit.r > 120 && lit.g > 120 && lit.b > 120);
}

#[test]
fn builtin_font_supports_ptbr_accents_alignment_flushing_and_scaling() {
    use ps2_engine::custom_font::TextAlign;
    use ps2_engine::font::{char_glyph_index, char_uv_rect};
    use ps2_engine::ui::BuiltinTextStyle;

    // PT-BR lowercase & uppercase accented glyphs map into slots 64..80 (zero extra VRAM)
    assert_eq!(char_glyph_index('ç'), char_glyph_index('Ç'));
    assert!(char_glyph_index('Ç') >= 64);
    assert!(char_glyph_index('ã') >= 64);
    assert!(char_glyph_index('é') >= 64);
    assert_ne!(char_uv_rect('ç'), char_uv_rect(' '));

    let mut swizzled = [0u8; FONT_ATLAS_W * FONT_ATLAS_H];
    let mut clut = [0u32; 256];
    bake_swizzled_font_atlas(&mut swizzled, &mut clut);
    let mut unswizzled = [0u8; FONT_ATLAS_W * FONT_ATLAS_H];
    unswizzle_psmct32_to_psmt8(&swizzled, &mut unswizzled, FONT_ATLAS_W, FONT_ATLAS_H);
    let (cu, cv, _, _) = char_uv_rect('Ç');
    let lit_pixels = (0..7)
        .flat_map(|r| (0..5).map(move |c| (c, r)))
        .filter(|&(c, r)| unswizzled[(cv as usize + r) * FONT_ATLAS_W + (cu as usize + c)] == 1)
        .count();
    assert!(lit_pixels >= 8, "expected baked Ç bitmap in 128x64 atlas");

    // Long PT-BR text flushes cleanly across small GIF packet chunks without losing chars
    let ui = UiContext::new(640.0, 448.0);
    let mut pkt = GifPacket::<32>::new();
    let mut flushes = 0usize;
    ui.draw_text_batched(
        &mut pkt,
        0,
        [320.0, 120.0],
        BuiltinTextStyle {
            scale: 1.5,
            align: TextAlign::Center,
            color: Rgba32::WHITE,
            shadow: true,
        },
        "Olá PlayStation 2!\nAção & Pontuação: 100%",
        |p| {
            let _ = p.finish_eop();
            p.clear();
            flushes += 1;
        },
    );
    assert!(flushes >= 4);
}
