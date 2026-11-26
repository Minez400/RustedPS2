use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use studio_core::memory_budget::compute_hardware_summary;
use studio_core::project::{decode_ps2scene_bytes, StudioProject};
use studio_core::project_io::{open_project_from_dir, parse_rps2_toml, save_project_to_disk};
use studio_core::settings::{EeRamProfile, Resolution, ScriptParam};

fn temp_test_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("rustedps2_task4_{tag}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn ee_ram_profile_scales_hardware_memory_budget_for_32_64_128mb() {
    let mut project = StudioProject::demo_default(PathBuf::from("."));

    project.settings.ee_ram_profile = EeRamProfile::Retail32Mb;
    let b32 = compute_hardware_summary(&project, 256 * 1024, 0, 0);
    assert_eq!(b32.ee.total_bytes, 32 * 1024 * 1024);

    project.settings.ee_ram_profile = EeRamProfile::System246_64Mb;
    let b64 = compute_hardware_summary(&project, 256 * 1024, 0, 0);
    assert_eq!(b64.ee.total_bytes, 64 * 1024 * 1024);
    assert_eq!(b64.ee.free_bytes - b32.ee.free_bytes, 32 * 1024 * 1024);

    project.settings.ee_ram_profile = EeRamProfile::DevKit128Mb;
    let b128 = compute_hardware_summary(&project, 256 * 1024, 0, 0);
    assert_eq!(b128.ee.total_bytes, 128 * 1024 * 1024);
    assert_eq!(b128.ee.free_bytes - b32.ee.free_bytes, 96 * 1024 * 1024);
}

#[test]
fn ps2scene_binary_round_trips_entities_lights_and_layers() {
    let project = StudioProject::demo_default(PathBuf::from("."));
    let raw = project.export_ps2scene_bytes();
    let decoded = decode_ps2scene_bytes(&raw).expect("valid .ps2scene bytes should decode");

    assert_eq!(decoded.entities.len(), project.scene.entities.len());
    assert_eq!(decoded.lights.len(), project.scene.lights.len());
    assert_eq!(decoded.clear_color, project.scene.clear_color);

    for (orig, dec) in project.scene.entities.iter().zip(decoded.entities.iter()) {
        assert_eq!(dec.id, orig.id);
        assert_eq!(dec.visible, orig.visible);
        assert_eq!(dec.layer, orig.layer);
        assert_eq!(dec.tint, orig.tint);
        assert!((dec.scale - orig.scale).abs() < 1e-4);
        assert!((dec.position[0] - orig.position[0]).abs() < 1e-4);
        assert!((dec.rotation_deg[1] - orig.rotation_deg[1]).abs() < 1e-2);
    }
}

#[test]
fn project_io_save_and_open_preserves_settings_ram_profile_scenes_and_no_demo_cubes() {
    let dir = temp_test_dir("roundtrip");
    let cargo_toml = "[package]\nname = \"my_real_ps2_game\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
    fs::write(dir.join("Cargo.toml"), cargo_toml).expect("write Cargo.toml");

    // 1. Opening a blank disk project MUST NOT inject demo cubes from StudioProject::demo_default!
    let mut blank = open_project_from_dir(&dir).expect("open blank Cargo project");
    assert_eq!(blank.name, "my_real_ps2_game");
    assert!(
        blank.scene.entities.is_empty(),
        "newly opened disk project without scenes must start empty, not with demo cubes"
    );

    // 2. Customize settings, 128 MB EE RAM profile, entities with scripts, and save to disk
    blank.settings.ee_ram_profile = EeRamProfile::DevKit128Mb;
    blank.settings.default_resolution = Resolution::Ntsc320x224;
    blank.settings.fb_16bit = true;
    blank.settings.title_id = "SLPS_123.45".into();
    blank.apply_settings_to_flags();

    let idx = blank.add_cube_entity();
    blank.scene.entities[idx].name = "Hero_Player".into();
    blank.scene.entities[idx].layer = 3;
    blank.scene.entities[idx].script_asset = Some("player_ctrl.rs".into());
    blank.scene.entities[idx].script_params = vec![ScriptParam {
        name: "move_speed".into(),
        value: "4.5".into(),
    }];

    let written = save_project_to_disk(&mut blank).expect("save project to disk");
    assert!(!written.is_empty());
    assert!(dir.join("rps2.toml").is_file());
    assert!(dir.join("scenes/Scene_Main.ps2scene").is_file());
    assert!(dir.join("scenes/Scene_Main.meta.toml").is_file());

    // 3. Re-open from disk and confirm full fidelity restoration
    let reopened = open_project_from_dir(&dir).expect("reopen saved project");
    assert_eq!(reopened.name, "my_real_ps2_game");
    assert_eq!(reopened.settings.ee_ram_profile, EeRamProfile::DevKit128Mb);
    assert_eq!(reopened.settings.default_resolution, Resolution::Ntsc320x224);
    assert!(reopened.settings.fb_16bit);
    assert_eq!(reopened.settings.title_id, "SLPS_123.45");
    assert_eq!(reopened.scene.entities.len(), 1);
    assert_eq!(reopened.scene.entities[0].name, "Hero_Player");
    assert_eq!(reopened.scene.entities[0].layer, 3);
    assert_eq!(
        reopened.scene.entities[0].script_asset.as_deref(),
        Some("player_ctrl.rs")
    );
    assert_eq!(reopened.scene.entities[0].script_params.len(), 1);

    // 4. Test direct rps2.toml parse override
    let mut custom = StudioProject::new_empty(dir.join("Cargo.toml"), "test".into());
    parse_rps2_toml(
        "[project]\nname = \"override_name\"\nvideo_mode = \"pal\"\nee_ram_profile = \"64mb\"\nresolution = \"640x512\"\n",
        &mut custom,
    );
    assert_eq!(custom.name, "override_name");
    assert_eq!(custom.settings.ee_ram_profile, EeRamProfile::System246_64Mb);
    assert!(custom.video_mode_pal);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn remove_light_updates_scene_and_supports_undo() {
    let mut project = StudioProject::demo_default(PathBuf::from("."));
    let before = project.scene.lights.len();
    assert!(before >= 2);
    assert!(project.remove_light(0));
    assert_eq!(project.scene.lights.len(), before - 1);
    assert!(!project.remove_light(99));
    assert!(project.undo());
    assert_eq!(project.scene.lights.len(), before);
}
