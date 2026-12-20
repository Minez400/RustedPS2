use ps2::render3d::{LightSlot, LightSystem, LightType, Render3d, SceneGraph, ShadowProjector, Transform3d};

#[test]
fn ps2_facade_exposes_phase4_3d_lights_camera_scene_and_shadows() {
    ps2::__rt::run_headless_frames(ps2::prelude::AppConfig::default(), 2, || {
        Render3d::set_view(60.0, 0.25, 250.0);
        Render3d::orbit_camera(0.2, 0.1);
        Render3d::pan_camera(1.0, 0.0);

        let mut lights = LightSystem::new([0.15, 0.15, 0.2]);
        lights.set_light(
            0,
            LightSlot {
                enabled: true,
                kind: LightType::Directional,
                position: [0.0; 3],
                direction: [0.4, 0.8, 0.4],
                diffuse: [0.9, 0.85, 0.8],
                specular: [0.3, 0.3, 0.3],
                shininess: 16.0,
                attenuation: [1.0, 0.0, 0.0],
            },
        );
        let mut graph = SceneGraph::<4>::new();
        let n = graph.spawn_root(Transform3d::from_position([0.0, 1.0, 0.0])).unwrap();
        graph.update_world_matrices();
        let _m = graph.world_matrix(n).unwrap();
        let _shadow = ShadowProjector::new([0.0, 1.0, 0.0], 1.0, 0.0, [0.0, -1.0, 0.0]);
    });
}
