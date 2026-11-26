use std::path::PathBuf;

use ps2_engine::ecs::World;
use studio_core::nodegraph::{LogicGraphSpec, LogicNode};
use studio_core::project::StudioProject;
use studio_core::vram_model::{simulate_vram_budget, VramSegmentKind};

#[test]
fn studio_project_exports_ps2scene_loaded_directly_by_ps2_engine_and_supports_undo_redo() {
    let mut proj = StudioProject::demo_default(PathBuf::from("F:/Projetos/IA/RustedPS2"));
    assert_eq!(proj.scene.entities.len(), 3);

    let idx = proj.add_cube_entity();
    assert_eq!(idx, 3);
    assert_eq!(proj.scene.entities.len(), 4);
    assert!(proj.undo());
    assert_eq!(proj.scene.entities.len(), 3);
    assert!(proj.redo());
    assert_eq!(proj.scene.entities.len(), 4);
    assert!(proj.remove_entity(3));
    assert_eq!(proj.scene.entities.len(), 3);

    // Export binary .ps2scene and load directly into the real #![no_std] ps2-engine World!
    let scene_bytes = proj.export_ps2scene_bytes();
    let mut world = World::<16>::new();
    let count = world.load_scene_bytes(&scene_bytes).expect("valid ps2scene");
    assert_eq!(count, 3);
    assert_eq!(world.alive_count(), 3);
}

#[test]
fn vram_simulator_reports_exact_4mb_budget_for_32bit_and_16bit_modes() {
    let proj = StudioProject::demo_default(PathBuf::from("."));
    let rep32 = simulate_vram_budget(640, 448, false, &proj.vram_textures);
    let rep16 = simulate_vram_budget(640, 448, true, &proj.vram_textures);

    assert_eq!(rep32.overflow_count, 0);
    assert_eq!(rep16.overflow_count, 0);
    assert!(rep16.free_bytes > rep32.free_bytes + 1_500_000);
    assert!(rep32
        .segments
        .iter()
        .any(|s| s.kind == VramSegmentKind::Framebuffer0));
    assert!(rep32.segments.iter().any(|s| s.kind == VramSegmentKind::Texture));
}

#[test]
fn node_graph_generates_clean_no_std_rust_logic() {
    let graph = LogicGraphSpec {
        nodes: vec![
            (0, LogicNode::OnStart),
            (1, LogicNode::SetClearColor { rgb: [12, 24, 48] }),
            (2, LogicNode::OnFrameUpdate),
            (
                3,
                LogicNode::RotateEntity {
                    entity_index: 0,
                    speed_xyz: [0.5, 1.0, 0.0],
                },
            ),
            (
                4,
                LogicNode::OnButtonPressed {
                    button: "CROSS".into(),
                },
            ),
            (
                5,
                LogicNode::TriggerRumble {
                    small_motor: true,
                    large_intensity: 200,
                },
            ),
        ],
        wires: vec![(0, 1), (2, 3), (3, 4), (4, 5)],
    };
    let code = graph.generate_rust_module();
    assert!(code.contains("generated_on_start"));
    assert!(code.contains("Rgba32::new(12, 24, 48, 0x80)"));
    assert!(code.contains("world.set_rotation(id, [time_sec * 0.500, time_sec * 1.000, time_sec * 0.000])"));
    assert!(code.contains("if pad.is_down(PadButtons::CROSS)"));
    assert!(code.contains("pad.set_rumble(true, 200)"));
}
