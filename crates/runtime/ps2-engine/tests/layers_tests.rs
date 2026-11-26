use ps2_engine::app::{AppConfig, Ps2App};
use ps2_engine::ecs::World;
use ps2_engine::layers::{Layer, LayerCmd, LayerQueue};
use ps2_formats::scene::{decode_entity_flags, encode_entity_flags};
use ps2_formats::{Ps2SceneEntity, Ps2SceneHeader, Rgba32};
use ps2_vu::math::Vec4;

#[test]
fn entity_flags_encode_and_decode_visibility_and_3bit_layer() {
    assert_eq!(decode_entity_flags(1), (true, 0));
    assert_eq!(decode_entity_flags(0), (false, 0));

    for vis in [false, true] {
        for layer in 0u8..=7 {
            let flags = encode_entity_flags(vis, layer);
            assert_eq!(decode_entity_flags(flags), (vis, layer));
        }
    }
}

#[test]
fn world_filters_by_layer_visibility_and_checks_collision_masks() {
    let mut world = World::<16>::new();
    let e_bg = world.spawn(Vec4::ZERO, [0.0; 3], 1.0, 1.0, None).unwrap();
    let e_actor = world
        .spawn(
            Vec4::point(1.0, 0.0, 0.0),
            [0.0; 3],
            1.0,
            1.0,
            Some(ps2_engine::ecs::MeshComponent {
                mesh_hash: 1,
                tex_hash: 2,
                tint: Rgba32::WHITE,
                visible: true,
            }),
        )
        .unwrap();

    world.set_entity_layer(e_bg, Layer::Background as u8);
    world.set_entity_layer(e_actor, Layer::Actors as u8);
    assert_eq!(world.entity_layer(e_bg), Some(0));
    assert_eq!(world.entity_layer(e_actor), Some(2));

    // Only Actors has a MeshComponent here; hide Actors layer and verify render visitor skips it
    let mut rendered = 0usize;
    world.for_each_renderable(|_, _, _, _| rendered += 1);
    assert_eq!(rendered, 1);

    world.set_layer_visible(Layer::Actors as u8, false);
    assert!(!world.is_layer_visible(Layer::Actors as u8));
    rendered = 0;
    world.for_each_renderable(|_, _, _, _| rendered += 1);
    assert_eq!(rendered, 0);

    // Collision masks between entity layers
    world.set_collision_mask(e_actor, 1 << (Layer::World3d as u8));
    world.set_collision_mask(e_bg, 1 << (Layer::Background as u8));
    assert!(!world.entities_collide_layers(e_actor, e_bg));
    world.set_collision_mask(e_actor, (1 << (Layer::Background as u8)) | (1 << (Layer::World3d as u8)));
    assert!(world.entities_collide_layers(e_actor, e_bg));
}

#[test]
fn layer_queue_sorts_out_of_order_submissions_from_background_to_debug() {
    let mut queue = LayerQueue::<16>::new();
    queue.push(Layer::HudFront, LayerCmd::Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0, color: Rgba32::WHITE });
    queue.push(Layer::Background, LayerCmd::Rect { x: 0.0, y: 0.0, w: 640.0, h: 448.0, color: Rgba32::BLACK });
    queue.push(Layer::HudBack, LayerCmd::Rect { x: 1.0, y: 1.0, w: 20.0, h: 20.0, color: Rgba32::WHITE });
    queue.push(Layer::HudFront, LayerCmd::Rect { x: 2.0, y: 2.0, w: 5.0, h: 5.0, color: Rgba32::WHITE });

    let mut visited_layers = Vec::new();
    queue.for_each_sorted_visible(|layer, _cmd| visited_layers.push(layer));
    assert_eq!(
        visited_layers,
        vec![Layer::Background, Layer::HudBack, Layer::HudFront, Layer::HudFront]
    );

    queue.set_visible(Layer::HudBack, false);
    visited_layers.clear();
    queue.for_each_sorted_visible(|layer, _| visited_layers.push(layer));
    assert_eq!(
        visited_layers,
        vec![Layer::Background, Layer::HudFront, Layer::HudFront]
    );
}

#[test]
fn ps2_scene_round_trips_entity_layer_and_app_flushes_deferred_layers() {
    let header = Ps2SceneHeader::new(1, 0, Rgba32::BLACK, [0.2, 0.2, 0.2]).to_le_bytes();
    let rec = Ps2SceneEntity {
        id: 7,
        flags: encode_entity_flags(true, Layer::Effects as u8),
        mesh_hash: 1,
        tex_hash: 2,
        tint: Rgba32::WHITE,
        pad0: 0,
        position: [0.0; 3],
        rot_x: 0.0,
        rot_y: 0.0,
        rot_z: 0.0,
        scale_uniform: 1.0,
        bounding_radius: 1.0,
    }
    .to_le_bytes();

    let mut bytes = Vec::new();
    bytes.extend_from_slice(&header);
    bytes.extend_from_slice(&rec);

    let mut world = World::<8>::new();
    world.load_scene_bytes(&bytes).unwrap();
    let mut seen_layer = None;
    world.for_each_renderable_layered(|id, _, _, _, layer| {
        let _ = id;
        seen_layer = Some(layer);
    });
    assert_eq!(seen_layer, Some(Layer::Effects as u8));

    let mut app = Ps2App::init(AppConfig::default());
    app.enable_layers(true);
    app.begin_frame();
    app.set_layer(Layer::HudFront);
    app.text(10.0, 10.0, Rgba32::WHITE, "Front");
    app.set_layer(Layer::Background);
    app.draw_rect_2d(0.0, 0.0, 640.0, 448.0, Rgba32::new(10, 20, 40, 0x80));
    app.draw_world();
    app.end_frame();
}
