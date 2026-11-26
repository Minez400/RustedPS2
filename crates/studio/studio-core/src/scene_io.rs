//! Binary `.ps2scene` + `.meta.toml` sidecar persistence and asset VRAM scanning.

use std::fs;
use std::path::PathBuf;
use std::path::Path;

use ps2_formats::PixelStorageMode;

use crate::project::{
    decode_ps2scene_bytes, EditorLight, SceneSnapshot, VramTextureEntry,
};
use crate::settings::{NamedScene, ScriptParam};

/// Serializes rich editor-only metadata (`name`, `mesh_asset`, `script_asset`, `script_params`,
/// `collision_mask`, disabled lights) alongside `.ps2scene`.
pub fn serialize_scene_sidecar(snapshot: &SceneSnapshot) -> String {
    let mut out = String::from("[scene]\n");
    for ent in &snapshot.entities {
        out.push_str(&format!(
            "\n[[entity]]\nid = {}\nname = \"{}\"\nmesh_asset = \"{}\"\ntexture_asset = \"{}\"\ncollision_mask = {}\n",
            ent.id,
            escape_toml(&ent.name),
            escape_toml(&ent.mesh_asset),
            escape_toml(&ent.texture_asset),
            ent.collision_mask
        ));
        if let Some(script) = &ent.script_asset {
            out.push_str(&format!("script_asset = \"{}\"\n", escape_toml(script)));
        }
        for p in &ent.script_params {
            out.push_str(&format!(
                "param = \"{}={}\"\n",
                escape_toml(&p.name),
                escape_toml(&p.value)
            ));
        }
    }
    for light in &snapshot.lights {
        out.push_str(&format!(
            "\n[[light]]\nname = \"{}\"\ndir_x = {}\ndir_y = {}\ndir_z = {}\nintensity = {}\ncolor_r = {}\ncolor_g = {}\ncolor_b = {}\nenabled = {}\n",
            escape_toml(&light.name),
            light.direction[0],
            light.direction[1],
            light.direction[2],
            light.intensity,
            light.color[0],
            light.color[1],
            light.color[2],
            light.enabled
        ));
    }
    out
}

/// Applies `.meta.toml` sidecar metadata onto a decoded binary `SceneSnapshot`.
pub fn apply_scene_sidecar(meta: &str, snapshot: &mut SceneSnapshot) {
    #[derive(Clone, Copy)]
    enum Section {
        None,
        Entity,
        Light,
    }

    let mut sec = Section::None;
    let mut ent_id: Option<u32> = None;
    let mut ent_idx: Option<usize> = None;
    let mut sidecar_lights: Vec<EditorLight> = Vec::new();
    let mut cur_light = EditorLight {
        name: "Dir_Light".into(),
        direction: [0.4, 0.7, 0.5],
        intensity: 0.7,
        color: [255, 255, 255],
        enabled: true,
    };
    let mut has_light = false;

    for raw in meta.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[entity]]" {
            if has_light {
                sidecar_lights.push(cur_light.clone());
                has_light = false;
            }
            sec = Section::Entity;
            ent_id = None;
            ent_idx = None;
            continue;
        }
        if line == "[[light]]" {
            if has_light {
                sidecar_lights.push(cur_light.clone());
            }
            sec = Section::Light;
            cur_light = EditorLight {
                name: format!("Dir_Light_{}", sidecar_lights.len() + 1),
                direction: [0.4, 0.7, 0.5],
                intensity: 0.7,
                color: [255, 255, 255],
                enabled: true,
            };
            has_light = true;
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            sec = Section::None;
            continue;
        }
        let Some((k, raw_v)) = line.split_once('=') else {
            continue;
        };
        let k = k.trim();
        let v = unquote(raw_v);
        match sec {
            Section::None => {}
            Section::Entity => {
                if k == "id" {
                    if let Ok(id) = v.parse::<u32>() {
                        ent_id = Some(id);
                        ent_idx = snapshot.entities.iter().position(|e| e.id == id);
                    }
                    continue;
                }
                let Some(idx) = ent_idx.or_else(|| {
                    ent_id.and_then(|id| snapshot.entities.iter().position(|e| e.id == id))
                }) else {
                    continue;
                };
                let ent = &mut snapshot.entities[idx];
                match k {
                    "name" => ent.name = v,
                    "mesh_asset" => ent.mesh_asset = v,
                    "texture_asset" => ent.texture_asset = v,
                    "collision_mask" => {
                        if let Ok(m) = v.parse::<u8>() {
                            ent.collision_mask = m;
                        }
                    }
                    "script_asset" => ent.script_asset = Some(v),
                    "param" => {
                        if let Some((pn, pv)) = v.split_once('=') {
                            ent.script_params.push(ScriptParam {
                                name: pn.to_string(),
                                value: pv.to_string(),
                            });
                        }
                    }
                    _ => {}
                }
            }
            Section::Light => match k {
                "name" => cur_light.name = v,
                "dir_x" => cur_light.direction[0] = v.parse().unwrap_or(cur_light.direction[0]),
                "dir_y" => cur_light.direction[1] = v.parse().unwrap_or(cur_light.direction[1]),
                "dir_z" => cur_light.direction[2] = v.parse().unwrap_or(cur_light.direction[2]),
                "intensity" => cur_light.intensity = v.parse().unwrap_or(cur_light.intensity),
                "color_r" => cur_light.color[0] = v.parse().unwrap_or(cur_light.color[0]),
                "color_g" => cur_light.color[1] = v.parse().unwrap_or(cur_light.color[1]),
                "color_b" => cur_light.color[2] = v.parse().unwrap_or(cur_light.color[2]),
                "enabled" => cur_light.enabled = parse_bool(&v),
                _ => {}
            },
        }
    }
    if has_light {
        sidecar_lights.push(cur_light);
    }
    if !sidecar_lights.is_empty() {
        snapshot.lights = sidecar_lights;
    }
}

pub(crate) fn scan_scene_files(scenes_dir: &Path) -> Vec<NamedScene> {
    let Ok(entries) = fs::read_dir(scenes_dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("ps2scene"))
        .collect();
    paths.sort();

    let mut scenes = Vec::new();
    for path in paths {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(mut snap) = decode_ps2scene_bytes(&bytes) else {
            continue;
        };
        let meta_path = path.with_extension("meta.toml");
        if let Ok(meta) = fs::read_to_string(&meta_path) {
            apply_scene_sidecar(&meta, &mut snap);
        }
        scenes.push(NamedScene {
            name: stem.to_string(),
            snapshot: snap,
        });
    }
    scenes
}

pub(crate) fn scan_vram_textures(root: &Path) -> Vec<VramTextureEntry> {
    let mut out = Vec::new();
    for rel in ["target/cooked", "assets"] {
        let Ok(entries) = fs::read_dir(root.join(rel)) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if ext == "ps2tex" {
                let name = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("tex.ps2tex")
                    .to_string();
                let (w, h, psm, clut) = fs::read(&p)
                    .ok()
                    .and_then(|b| ps2_formats::Ps2TexHeader::from_le_bytes(&b).ok())
                    .map(|hdr| {
                        let clut = match hdr.psm {
                            PixelStorageMode::Psmt8 => 256,
                            PixelStorageMode::Psmt4 => 16,
                            _ => 0,
                        };
                        (hdr.width, hdr.height, hdr.psm, clut)
                    })
                    .unwrap_or((64, 64, PixelStorageMode::Psmt8, 256));
                if !out.iter().any(|t: &VramTextureEntry| t.name == name) {
                    out.push(VramTextureEntry {
                        name,
                        width: w,
                        height: h,
                        psm,
                        clut_entries: clut,
                    });
                }
            }
        }
    }
    out
}

pub(crate) fn unquote(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s[1..s.len() - 1]
            .replace("\\\"", "\"")
            .replace("\\\\", "\\")
    } else {
        s.to_string()
    }
}

pub(crate) fn escape_toml(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

pub(crate) fn parse_bool(raw: &str) -> bool {
    matches!(raw.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes")
}
