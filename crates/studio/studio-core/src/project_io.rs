//! Zero-dependency disk loader and saver for RustedPS2 projects (`Cargo.toml`, `rps2.toml`,
//! and `scenes/*.ps2scene` + `.meta.toml` sidecars).

use std::fs;
use std::path::{Path, PathBuf};

pub use crate::scene_io::{apply_scene_sidecar, serialize_scene_sidecar};
use crate::project::StudioProject;
use crate::scene_io::{escape_toml, parse_bool, scan_scene_files, scan_vram_textures, unquote};
use crate::settings::{EeRamProfile, Resolution};

/// Extracts `[package] name = "..."` from a Rust `Cargo.toml`.
pub fn parse_package_name_from_cargo_toml(cargo_toml: &str) -> Option<String> {
    let mut in_package = false;
    for raw_line in cargo_toml.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_package = line == "[package]";
            continue;
        }
        if in_package {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "name" {
                    return Some(unquote(v));
                }
            }
        }
    }
    None
}

/// Parses `rps2.toml` fields into `project` without discarding unspecified defaults.
pub fn parse_rps2_toml(toml_str: &str, project: &mut StudioProject) {
    for raw_line in toml_str.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() || (line.starts_with('[') && line.ends_with(']')) {
            continue;
        }
        let Some((key, raw_val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = unquote(raw_val);
        match key {
            "name" if !val.is_empty() => project.name = val,
            "video_mode" => {
                project.video_mode_pal = val.eq_ignore_ascii_case("pal");
                if project.video_mode_pal
                    && project.settings.default_resolution == Resolution::Ntsc640x448
                {
                    project.settings.default_resolution = Resolution::Pal640x512;
                }
            }
            "title_id" if !val.is_empty() => project.settings.title_id = val,
            "initial_scene" if !val.is_empty() => project.settings.initial_scene = val,
            "resolution" => {
                if let Some(res) = parse_resolution_str(&val) {
                    project.settings.default_resolution = res;
                }
            }
            "fb_16bit" => project.settings.fb_16bit = parse_bool(&val),
            "flicker_filter" => project.settings.flicker_filter = parse_bool(&val),
            "ee_ram_profile" => {
                project.settings.ee_ram_profile = EeRamProfile::from_toml_value(&val);
            }
            _ => {
                if let Some(idx_str) = key.strip_prefix("layer") {
                    if let Ok(idx) = idx_str.parse::<usize>() {
                        if idx < 8 && !val.is_empty() {
                            project.settings.collision_layers[idx] = val;
                        }
                    }
                }
            }
        }
    }
    project.apply_settings_to_flags();
}

/// Serializes `project` configuration into clean `rps2.toml`.
pub fn format_rps2_toml(project: &StudioProject) -> String {
    let vmode = if project.video_mode_pal { "pal" } else { "ntsc" };
    let (w, h) = project.settings.default_resolution.dimensions();
    let mut out = format!(
        "[project]\nname = \"{}\"\nvideo_mode = \"{vmode}\"\ntitle_id = \"{}\"\ninitial_scene = \"{}\"\nresolution = \"{w}x{h}\"\nfb_16bit = {}\nflicker_filter = {}\nee_ram_profile = \"{}\"\n\n[layers]\n",
        escape_toml(&project.name),
        escape_toml(&project.settings.title_id),
        escape_toml(&project.settings.initial_scene),
        project.settings.fb_16bit,
        project.settings.flicker_filter,
        project.settings.ee_ram_profile.toml_value(),
    );
    for (i, layer) in project.settings.collision_layers.iter().enumerate() {
        out.push_str(&format!("layer{i} = \"{}\"\n", escape_toml(layer)));
    }
    out
}

/// Opens a real RustedPS2 Cargo project from `dir` without ever injecting synthetic demo cubes.
pub fn open_project_from_dir(dir: &Path) -> Result<StudioProject, String> {
    let manifest_path = dir.join("Cargo.toml");
    if !manifest_path.is_file() {
        return Err(format!("No Cargo.toml found in '{}'", dir.display()));
    }
    let cargo_raw = fs::read_to_string(&manifest_path).map_err(|e| e.to_string())?;
    let fallback_name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("ps2_project")
        .to_string();
    let crate_name = parse_package_name_from_cargo_toml(&cargo_raw).unwrap_or(fallback_name);

    let mut project = StudioProject::new_empty(manifest_path, crate_name);
    if let Ok(rps2_raw) = fs::read_to_string(dir.join("rps2.toml")) {
        parse_rps2_toml(&rps2_raw, &mut project);
    }

    let scenes_dir = dir.join("scenes");
    let loaded_scenes = scan_scene_files(&scenes_dir);
    if !loaded_scenes.is_empty() {
        let init_idx = loaded_scenes
            .iter()
            .position(|s| s.name == project.settings.initial_scene)
            .unwrap_or(0);
        project.scenes = loaded_scenes;
        project.active_scene_index = init_idx;
        project.scene = project.scenes[init_idx].snapshot.clone();
    } else if !project.scenes.is_empty() {
        project.scenes[0].name = project.settings.initial_scene.clone();
    }

    project.vram_textures = scan_vram_textures(dir);
    project.recompute_next_entity_id();
    Ok(project)
}

/// Saves `rps2.toml`, all `scenes/<name>.ps2scene` binaries + `.meta.toml` sidecars, and `target/<name>.ps2scene`.
pub fn save_project_to_disk(project: &mut StudioProject) -> Result<Vec<PathBuf>, String> {
    let root = project
        .manifest_path
        .parent()
        .ok_or_else(|| "invalid Cargo.toml manifest path".to_string())?
        .to_path_buf();
    project.sync_active_scene();

    let mut written = Vec::new();
    let rps2_path = root.join("rps2.toml");
    fs::write(&rps2_path, format_rps2_toml(project)).map_err(|e| e.to_string())?;
    written.push(rps2_path);

    let scenes_dir = root.join("scenes");
    fs::create_dir_all(&scenes_dir).map_err(|e| e.to_string())?;
    for named in &project.scenes {
        let stem = sanitize_scene_stem(&named.name);
        let bin_path = scenes_dir.join(format!("{stem}.ps2scene"));
        let meta_path = scenes_dir.join(format!("{stem}.meta.toml"));
        fs::write(&bin_path, StudioProject::encode_snapshot_bytes(&named.snapshot))
            .map_err(|e| e.to_string())?;
        fs::write(&meta_path, serialize_scene_sidecar(&named.snapshot))
            .map_err(|e| e.to_string())?;
        written.push(bin_path);
        written.push(meta_path);
    }

    let target_dir = root.join("target");
    fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;
    let active_bin = target_dir.join(format!("{}.ps2scene", project.name));
    fs::write(&active_bin, project.export_ps2scene_bytes()).map_err(|e| e.to_string())?;
    written.push(active_bin);
    Ok(written)
}

fn parse_resolution_str(raw: &str) -> Option<Resolution> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "320x224" => Some(Resolution::Ntsc320x224),
        "512x448" => Some(Resolution::Ntsc512x448),
        "640x448" => Some(Resolution::Ntsc640x448),
        "640x448p" | "480p" => Some(Resolution::Ntsc640x448Progressive),
        "640x512" => Some(Resolution::Pal640x512),
        _ => None,
    }
}

fn sanitize_scene_stem(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    if s.is_empty() {
        "Scene_Main".into()
    } else {
        s
    }
}
