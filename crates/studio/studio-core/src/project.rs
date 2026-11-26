//! Headless RustedPS2 Studio project model, Undo/Redo history, and binary `.ps2scene` exporter.

use std::path::PathBuf;

use ps2_formats::scene::{decode_entity_flags, encode_entity_flags};
use ps2_formats::{
    fnv1a_64, FormatError, PixelStorageMode, Ps2SceneEntity, Ps2SceneHeader, Ps2SceneLight, Rgba32,
};

use crate::settings::{NamedScene, ProjectSettings, ScriptParam};

#[derive(Clone, Debug, PartialEq)]
pub struct EditorEntity {
    pub id: u32,
    pub name: String,
    pub mesh_asset: String,
    pub texture_asset: String,
    pub position: [f32; 3],
    pub rotation_deg: [f32; 3],
    pub scale: f32,
    pub bounding_radius: f32,
    pub tint: [u8; 3],
    pub visible: bool,
    pub layer: u8,
    pub collision_mask: u8,
    pub script_asset: Option<String>,
    pub script_params: Vec<ScriptParam>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditorLight {
    pub name: String,
    pub direction: [f32; 3],
    pub intensity: f32,
    pub color: [u8; 3],
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VramTextureEntry {
    pub name: String,
    pub width: u16,
    pub height: u16,
    pub psm: PixelStorageMode,
    pub clut_entries: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneSnapshot {
    pub entities: Vec<EditorEntity>,
    pub lights: Vec<EditorLight>,
    pub clear_color: [u8; 3],
    pub ambient_rgb: [f32; 3],
}

/// Complete RustedPS2 Studio workspace project state (Pyrite64-inspired `.rps2proj` model).
#[derive(Clone, Debug)]
pub struct StudioProject {
    pub name: String,
    pub manifest_path: PathBuf,
    pub pcsx2_path: Option<PathBuf>,
    pub video_mode_pal: bool,
    pub framebuffer_16bit: bool,
    pub settings: ProjectSettings,
    pub scene: SceneSnapshot,
    pub scenes: Vec<NamedScene>,
    pub active_scene_index: usize,
    pub layer_visibility_mask: u8,
    pub vram_textures: Vec<VramTextureEntry>,
    next_entity_id: u32,
    undo_stack: Vec<SceneSnapshot>,
    redo_stack: Vec<SceneSnapshot>,
}

impl StudioProject {
    /// Creates a rich starter 3D scene matching our live `engine-demo` so the editor opens ready to inspect & build!
    pub fn demo_default(workspace_root: PathBuf) -> Self {
        let scene = SceneSnapshot {
            entities: vec![
                EditorEntity {
                    id: 1,
                    name: "Center_Cube".into(),
                    mesh_asset: "cube_center.ps2mesh".into(),
                    texture_asset: "tech_tile.ps2tex".into(),
                    position: [0.0, 0.0, 0.0],
                    rotation_deg: [20.0, 35.0, 8.0],
                    scale: 1.15,
                    bounding_radius: 1.8,
                    tint: [255, 240, 225],
                    visible: true,
                    layer: 2,
                    collision_mask: 0xFF,
                    script_asset: Some("center_spin.rs".into()),
                    script_params: vec![ScriptParam {
                        name: "spin_speed".into(),
                        value: "0.9".into(),
                    }],
                },
                EditorEntity {
                    id: 2,
                    name: "Orbiter_Cyan".into(),
                    mesh_asset: "cube_orbiter.ps2mesh".into(),
                    texture_asset: "tech_tile.ps2tex".into(),
                    position: [-2.5, 0.45, 0.6],
                    rotation_deg: [12.0, -45.0, 0.0],
                    scale: 0.55,
                    bounding_radius: 1.0,
                    tint: [110, 235, 255],
                    visible: true,
                    layer: 1,
                    collision_mask: 0xFF,
                    script_asset: None,
                    script_params: Vec::new(),
                },
                EditorEntity {
                    id: 3,
                    name: "Orbiter_Rose".into(),
                    mesh_asset: "cube_orbiter.ps2mesh".into(),
                    texture_asset: "tech_tile.ps2tex".into(),
                    position: [2.5, -0.45, -0.6],
                    rotation_deg: [-15.0, 60.0, 18.0],
                    scale: 0.55,
                    bounding_radius: 1.0,
                    tint: [255, 150, 195],
                    visible: true,
                    layer: 3,
                    collision_mask: 0xFF,
                    script_asset: None,
                    script_params: Vec::new(),
                },
            ],
            lights: vec![
                EditorLight {
                    name: "Key_Sun".into(),
                    direction: [0.45, 0.75, 0.55],
                    intensity: 0.85,
                    color: [255, 245, 230],
                    enabled: true,
                },
                EditorLight {
                    name: "Rim_Blue".into(),
                    direction: [-0.6, -0.2, 0.4],
                    intensity: 0.35,
                    color: [110, 150, 255],
                    enabled: true,
                },
            ],
            clear_color: [10, 16, 30],
            ambient_rgb: [0.22, 0.25, 0.30],
        };

        let settings = ProjectSettings::default();
        let initial_scene = NamedScene {
            name: settings.initial_scene.clone(),
            snapshot: scene.clone(),
        };

        Self {
            name: "engine-demo".into(),
            manifest_path: workspace_root.join("crates/runtime/examples/engine-demo/Cargo.toml"),
            pcsx2_path: None,
            video_mode_pal: false,
            framebuffer_16bit: false,
            settings,
            scene,
            scenes: vec![initial_scene],
            active_scene_index: 0,
            layer_visibility_mask: 0xFF,
            vram_textures: vec![
                VramTextureEntry {
                    name: "font_atlas_5x7.ps2tex".into(),
                    width: 128,
                    height: 64,
                    psm: PixelStorageMode::Psmt8,
                    clut_entries: 256,
                },
                VramTextureEntry {
                    name: "tech_tile.ps2tex".into(),
                    width: 64,
                    height: 64,
                    psm: PixelStorageMode::Psmt8,
                    clut_entries: 256,
                },
            ],
            next_entity_id: 4,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    /// Creates an empty project with a blank scene — used when the user scaffolds a new project.
    pub fn new_empty(manifest_path: PathBuf, name: String) -> Self {
        let empty_scene = SceneSnapshot {
            entities: Vec::new(),
            lights: Vec::new(),
            clear_color: [30, 30, 50],
            ambient_rgb: [0.22, 0.25, 0.30],
        };
        let settings = ProjectSettings::default();
        let initial_scene = NamedScene {
            name: settings.initial_scene.clone(),
            snapshot: empty_scene.clone(),
        };

        Self {
            name,
            manifest_path,
            pcsx2_path: None,
            video_mode_pal: false,
            framebuffer_16bit: false,
            settings,
            scene: empty_scene,
            scenes: vec![initial_scene],
            active_scene_index: 0,
            layer_visibility_mask: 0xFF,
            vram_textures: Vec::new(),
            next_entity_id: 1,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn push_undo_snapshot(&mut self) {
        self.undo_stack.push(self.scene.clone());
        if self.undo_stack.len() > 64 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.scene.clone());
            self.scene = prev;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.scene.clone());
            self.scene = next;
            true
        } else {
            false
        }
    }

    pub fn add_cube_entity(&mut self) -> usize {
        self.push_undo_snapshot();
        let id = self.next_entity_id;
        self.next_entity_id += 1;
        let offset = ((id % 5) as f32 - 2.0) * 1.2;
        self.scene.entities.push(EditorEntity {
            id,
            name: format!("Cube_{id:02}"),
            mesh_asset: "cube.ps2mesh".into(),
            texture_asset: "tech_tile.ps2tex".into(),
            position: [offset, 0.25, 0.0],
            rotation_deg: [0.0, 25.0 * (id as f32), 0.0],
            scale: 0.75,
            bounding_radius: 1.2,
            tint: [220, 235, 255],
            visible: true,
            layer: 1,
            collision_mask: 0xFF,
            script_asset: None,
            script_params: Vec::new(),
        });
        self.scene.entities.len() - 1
    }

    pub fn is_layer_visible(&self, layer: u8) -> bool {
        (self.layer_visibility_mask & (1u8 << (layer & 0x07))) != 0
    }

    pub fn set_layer_visible(&mut self, layer: u8, visible: bool) {
        let bit = 1u8 << (layer & 0x07);
        if visible {
            self.layer_visibility_mask |= bit;
        } else {
            self.layer_visibility_mask &= !bit;
        }
    }

    pub fn is_entity_viewport_visible(&self, ent: &EditorEntity) -> bool {
        ent.visible && self.is_layer_visible(ent.layer)
    }

    pub fn active_scene_name(&self) -> &str {
        self.scenes
            .get(self.active_scene_index)
            .map(|s| s.name.as_str())
            .unwrap_or("Scene_Main")
    }

    pub fn add_scene(&mut self, name: &str) -> usize {
        if let Some(slot) = self.scenes.get_mut(self.active_scene_index) {
            slot.snapshot = self.scene.clone();
        }
        let clean = if name.trim().is_empty() {
            format!("Scene_{}", self.scenes.len() + 1)
        } else {
            name.trim().to_string()
        };
        self.scenes.push(NamedScene {
            name: clean,
            snapshot: SceneSnapshot {
                entities: Vec::new(),
                lights: self.scene.lights.clone(),
                clear_color: self.scene.clear_color,
                ambient_rgb: self.scene.ambient_rgb,
            },
        });
        self.scenes.len() - 1
    }

    pub fn switch_scene(&mut self, index: usize) -> bool {
        if index >= self.scenes.len() {
            return false;
        }
        if let Some(cur) = self.scenes.get_mut(self.active_scene_index) {
            cur.snapshot = self.scene.clone();
        }
        self.active_scene_index = index;
        self.scene = self.scenes[index].snapshot.clone();
        self.undo_stack.clear();
        self.redo_stack.clear();
        true
    }

    /// Synchronizes resolution & bit-depth flags between `ProjectSettings` and VRAM toggles.
    pub fn apply_settings_to_flags(&mut self) {
        self.framebuffer_16bit = self.settings.fb_16bit;
        self.video_mode_pal =
            self.settings.default_resolution.crtc_timing(false).video_mode
                == ps2_hal::syscall::VideoMode::Pal;
    }

    pub fn remove_entity(&mut self, index: usize) -> bool {
        if index < self.scene.entities.len() {
            self.push_undo_snapshot();
            self.scene.entities.remove(index);
            true
        } else {
            false
        }
    }

    pub fn remove_light(&mut self, index: usize) -> bool {
        if index < self.scene.lights.len() {
            self.push_undo_snapshot();
            self.scene.lights.remove(index);
            true
        } else {
            false
        }
    }

    pub fn sync_active_scene(&mut self) {
        if let Some(slot) = self.scenes.get_mut(self.active_scene_index) {
            slot.snapshot = self.scene.clone();
        }
        self.recompute_next_entity_id();
    }

    pub fn recompute_next_entity_id(&mut self) {
        let mut max_id = 0u32;
        for e in &self.scene.entities {
            max_id = max_id.max(e.id);
        }
        for s in &self.scenes {
            for e in &s.snapshot.entities {
                max_id = max_id.max(e.id);
            }
        }
        self.next_entity_id = max_id + 1;
    }

    /// Exports the live Studio scene into the exact `#![no_std]` binary `.ps2scene` format
    /// consumed directly by `ps2_engine::ecs::World::load_scene_bytes` on the PlayStation 2!
    pub fn export_ps2scene_bytes(&self) -> Vec<u8> {
        Self::encode_snapshot_bytes(&self.scene)
    }

    /// Encodes an arbitrary `SceneSnapshot` into binary `.ps2scene` format.
    pub fn encode_snapshot_bytes(snapshot: &SceneSnapshot) -> Vec<u8> {
        let enabled_lights: Vec<&EditorLight> =
            snapshot.lights.iter().filter(|l| l.enabled).take(3).collect();
        let header = Ps2SceneHeader::new(
            snapshot.entities.len() as u16,
            enabled_lights.len() as u16,
            Rgba32::new(
                snapshot.clear_color[0],
                snapshot.clear_color[1],
                snapshot.clear_color[2],
                0x80,
            ),
            snapshot.ambient_rgb,
        );

        let mut out = Vec::with_capacity(
            Ps2SceneHeader::SIZE
                + snapshot.entities.len() * Ps2SceneEntity::SIZE
                + enabled_lights.len() * Ps2SceneLight::SIZE,
        );
        out.extend_from_slice(&header.to_le_bytes());

        for ent in &snapshot.entities {
            let rec = Ps2SceneEntity {
                id: ent.id,
                flags: encode_entity_flags(ent.visible, ent.layer),
                mesh_hash: fnv1a_64(&ent.mesh_asset),
                tex_hash: fnv1a_64(&ent.texture_asset),
                tint: Rgba32::new(ent.tint[0], ent.tint[1], ent.tint[2], 0x80),
                pad0: 0,
                position: ent.position,
                rot_x: ent.rotation_deg[0].to_radians(),
                rot_y: ent.rotation_deg[1].to_radians(),
                rot_z: ent.rotation_deg[2].to_radians(),
                scale_uniform: ent.scale,
                bounding_radius: ent.bounding_radius,
            };
            out.extend_from_slice(&rec.to_le_bytes());
        }

        for light in enabled_lights {
            let rec = Ps2SceneLight::new(
                light.direction,
                light.intensity,
                Rgba32::new(light.color[0], light.color[1], light.color[2], 0x80),
            );
            out.extend_from_slice(&rec.to_le_bytes());
        }
        out
    }
}

/// Decodes a binary `.ps2scene` buffer back into an editable Studio `SceneSnapshot`.
pub fn decode_ps2scene_bytes(bytes: &[u8]) -> Result<SceneSnapshot, FormatError> {
    let header = Ps2SceneHeader::from_le_bytes(bytes)?;
    let mut offset = Ps2SceneHeader::SIZE;

    let mut entities = Vec::with_capacity(header.entity_count as usize);
    for _ in 0..header.entity_count {
        let rec = Ps2SceneEntity::from_le_bytes(&bytes[offset..])?;
        offset += Ps2SceneEntity::SIZE;
        let (visible, layer) = decode_entity_flags(rec.flags);
        entities.push(EditorEntity {
            id: rec.id,
            name: format!("Entity_{}", rec.id),
            mesh_asset: "cube.ps2mesh".into(),
            texture_asset: "tech_tile.ps2tex".into(),
            position: rec.position,
            rotation_deg: [
                rec.rot_x.to_degrees(),
                rec.rot_y.to_degrees(),
                rec.rot_z.to_degrees(),
            ],
            scale: rec.scale_uniform,
            bounding_radius: rec.bounding_radius,
            tint: [rec.tint.r, rec.tint.g, rec.tint.b],
            visible,
            layer,
            collision_mask: 0xFF,
            script_asset: None,
            script_params: Vec::new(),
        });
    }

    let mut lights = Vec::with_capacity(header.light_count as usize);
    for i in 0..header.light_count {
        let rec = Ps2SceneLight::from_le_bytes(&bytes[offset..])?;
        offset += Ps2SceneLight::SIZE;
        lights.push(EditorLight {
            name: format!("Dir_Light_{}", i + 1),
            direction: rec.direction,
            intensity: rec.intensity,
            color: [rec.color.r, rec.color.g, rec.color.b],
            enabled: true,
        });
    }

    Ok(SceneSnapshot {
        entities,
        lights,
        clear_color: [
            header.clear_color.r,
            header.clear_color.g,
            header.clear_color.b,
        ],
        ambient_rgb: header.ambient_rgb,
    })
}
