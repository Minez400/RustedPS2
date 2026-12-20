use ps2_engine::camera::Camera;
use ps2_engine::camera_ctrl::CameraCtrl;
use ps2_engine::lights_ext::{LightSlot, LightSystem, LightType};
use ps2_engine::scene_graph::{SceneGraph, ShadowProjector, Transform3d, VertexList};
use ps2_formats::Rgba32;
use ps2_vu::math::Vec4;

#[test]
fn camera_ctrl_supports_orbit_pan_dolly_zoom_and_restore() {
    let mut cam = Camera::new(Vec4::point(0.0, 0.0, 10.0), Vec4::point(0.0, 0.0, 0.0), 640.0 / 448.0);
    let saved = cam.snapshot();

    cam.orbit(core::f32::consts::FRAC_PI_2, 0.0);
    // Rotating 90 deg around +Y preserves distance 10 to target and moves X/Z
    let d = cam.position.sub3(cam.target);
    let dist = ps2_vu::trig::sqrt_f32(d.dot3(d));
    assert!((dist - 10.0).abs() < 1e-3);
    assert!(d.x.abs() > 9.0);

    cam.restore(saved);
    assert!((cam.position.z - 10.0).abs() < 1e-4);

    cam.dolly(2.0);
    assert!((cam.target.z - (-2.0)).abs() < 1e-3);

    cam.pan(3.0, 1.5);
    assert!((cam.position.y - 1.5).abs() < 1e-3);

    // Close-zoom orbit pitch must still rotate cleanly (polar guard scaled by radius^2)
    let mut close_cam =
        Camera::new(Vec4::point(0.0, 0.0, 0.02), Vec4::point(0.0, 0.0, 0.0), 640.0 / 448.0);
    close_cam.orbit(0.0, 0.5);
    assert!(
        close_cam.position.y.abs() > 0.005,
        "close-zoom pitch locked up: pos={:?}",
        close_cam.position
    );
}

#[test]
fn four_light_system_evaluates_directional_point_and_specular_shading() {
    let mut sys = LightSystem::new([0.1, 0.1, 0.1]);
    sys.set_light(
        0,
        LightSlot {
            enabled: true,
            kind: LightType::Directional,
            position: [0.0; 3],
            direction: [0.0, 1.0, 0.0],
            diffuse: [0.6, 0.5, 0.4],
            specular: [0.3, 0.3, 0.3],
            shininess: 16.0,
            attenuation: [1.0, 0.0, 0.0],
        },
    );
    sys.set_light(
        1,
        LightSlot {
            enabled: true,
            kind: LightType::Point,
            position: [0.0, 2.0, 0.0],
            direction: [0.0, -1.0, 0.0],
            diffuse: [0.4, 0.4, 0.4],
            specular: [0.0; 3],
            shininess: 8.0,
            attenuation: [1.0, 0.25, 0.0],
        },
    );

    let shaded = sys.shade_vertex(
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 5.0, 0.0],
        Rgba32::WHITE,
    );
    assert!(shaded.r > 200);
    assert!(shaded.g > 180);
}

#[test]
fn scene_graph_propagates_parent_child_transforms_and_shadow_projector_builds_quad() {
    let mut graph = SceneGraph::<8>::new();
    let root = graph
        .spawn_root(Transform3d::from_position([10.0, 0.0, 0.0]))
        .expect("spawn root");
    let child = graph
        .spawn_child(root, Transform3d::from_position([0.0, 5.0, 0.0]))
        .expect("spawn child");

    graph.update_world_matrices();
    let world_m = graph.world_matrix(child).expect("child world matrix");
    assert!((world_m.cols[3].x - 10.0).abs() < 1e-4);
    assert!((world_m.cols[3].y - 5.0).abs() < 1e-4);

    let proj = ShadowProjector::new([10.0, 5.0, 0.0], 1.5, 0.0, [0.0, -1.0, 0.0]);
    let quad = proj.shadow_quad();
    assert!((quad[0].y - 0.01).abs() < 1e-3, "shadow must sit slightly above ground_y");

    let mut vlist = VertexList::<16>::new();
    vlist.push_vertex([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0], Rgba32::WHITE).unwrap();
    vlist.push_vertex([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0], Rgba32::WHITE).unwrap();
    vlist.push_vertex([0.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 1.0], Rgba32::WHITE).unwrap();
    assert_eq!(vlist.len(), 3);
}
