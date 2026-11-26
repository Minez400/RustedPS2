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

#[test]
fn strips_ansi_escape_sequences_cleanly_for_log_export() {
    use studio_core::memory_budget::strip_ansi_codes;

    let raw = "\x1b[1;32mFinished\x1b[0m release [optimized] \x1b[31merror[E0001]\x1b[0m";
    assert_eq!(
        strip_ansi_codes(raw),
        "Finished release [optimized] error[E0001]"
    );
}

#[test]
fn computes_full_ps2_ee_vram_spu2_and_iso_hardware_budgets() {
    use studio_core::memory_budget::compute_hardware_summary;

    let proj = StudioProject::demo_default(PathBuf::from("."));
    let summary = compute_hardware_summary(&proj, 512 * 1024, 128 * 1024, 256 * 1024);
    assert_eq!(summary.ee.total_bytes, 32 * 1024 * 1024);
    assert!(summary.ee.free_bytes > 28 * 1024 * 1024);
    assert_eq!(summary.spu2.total_bytes, 2 * 1024 * 1024);
    assert_eq!(summary.spu2.free_bytes, 2 * 1024 * 1024 - 128 * 1024);
    assert!(summary.iso.dvd_sectors >= (512 * 1024 + 256 * 1024) / 2048);
}

#[test]
fn project_supports_multiple_named_scenes_settings_and_ps2_script_codegen() {
    use ps2_hal::gs_priv::Resolution;

    let mut proj = StudioProject::demo_default(PathBuf::from("."));
    assert_eq!(proj.settings.title_id, "SLUS_999.00");
    assert_eq!(proj.settings.default_resolution, Resolution::Ntsc640x448);

    let level2 = proj.add_scene("Level_Cave");
    assert!(proj.switch_scene(level2));
    assert_eq!(proj.active_scene_name(), "Level_Cave");
    assert_eq!(proj.scene.entities.len(), 0);
    assert!(proj.switch_scene(0));
    assert_eq!(proj.scene.entities.len(), 3);

    let graph = LogicGraphSpec {
        nodes: vec![
            (0, LogicNode::OnStart),
            (1, LogicNode::SetClearColor { rgb: [20, 30, 40] }),
        ],
        wires: vec![(0, 1)],
    };
    let script = graph.generate_ps2_script_module("PlayerOrbit");
    assert!(script.contains("use ps2::prelude::*;"));
    assert!(script.contains("#[ps2::script]"));
}

#[test]
fn studio_project_exports_entity_layers_and_tracks_visibility_mask() {
    let mut proj = StudioProject::demo_default(PathBuf::from("."));
    assert_eq!(proj.layer_visibility_mask, 0xFF);

    proj.scene.entities[0].layer = 2; // Actors
    proj.scene.entities[1].layer = 1; // World3D
    proj.scene.entities[2].layer = 3; // Effects
    proj.scene.entities[0].collision_mask = 0b0000_0110;

    let bytes = proj.export_ps2scene_bytes();
    let mut world = World::<16>::new();
    world.load_scene_bytes(&bytes).expect("scene loads cleanly");

    let mut collected_layers = Vec::new();
    world.for_each_renderable_layered(|_id, _pos, _r, _mesh, layer| {
        collected_layers.push(layer);
    });
    assert_eq!(collected_layers, vec![2, 1, 3]);

    assert!(proj.is_entity_viewport_visible(&proj.scene.entities[0]));
    proj.set_layer_visible(2, false);
    assert!(!proj.is_layer_visible(2));
    assert!(!proj.is_entity_viewport_visible(&proj.scene.entities[0]));
    assert!(proj.is_entity_viewport_visible(&proj.scene.entities[1]));
}
