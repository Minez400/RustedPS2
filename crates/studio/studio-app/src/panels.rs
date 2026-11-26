//! Dockable Hierarchy, Inspector, Asset Browser / Cooker, and Console + Toolchain Doctor panels.

use std::path::PathBuf;

use eframe::egui::{self, Color32, RichText};
use ps2_cli::cook_cmd::{run_cook_audio, run_cook_mesh, run_cook_tex};
use ps2_cli::doctor::CheckItem;
use ps2_formats::PixelStorageMode;
use studio_core::project::{SceneSnapshot, StudioProject, VramTextureEntry};

pub struct AssetCookerUiState {
    pub input_path: String,
    pub output_path: String,
    pub tex_psm: String,
    pub new_tex_name: String,
    pub new_tex_size: u16,
}

impl Default for AssetCookerUiState {
    fn default() -> Self {
        Self {
            input_path: "assets/hero.png".into(),
            output_path: "target/cooked/hero.ps2tex".into(),
            tex_psm: "psmt8".into(),
            new_tex_name: "level_diffuse.ps2tex".into(),
            new_tex_size: 128,
        }
    }
}

pub fn show_hierarchy(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    selected_entity: &mut Option<usize>,
    selected_light: &mut Option<usize>,
) {
    ui.horizontal(|ui| {
        if ui.button("+ Cube").clicked() {
            let idx = project.add_cube_entity();
            *selected_entity = Some(idx);
            *selected_light = None;
        }
        if let Some(idx) = *selected_entity {
            if ui.button("Delete").clicked() && project.remove_entity(idx) {
                *selected_entity = None;
            }
        }
    });
    ui.separator();

    ui.label(RichText::new("Scene Entities").strong().color(Color32::from_rgb(130, 210, 255)));
    for (idx, ent) in project.scene.entities.iter().enumerate() {
        let selected = *selected_entity == Some(idx);
        let vis_tag = if ent.visible { "[V]" } else { "[H]" };
        if ui
            .selectable_label(selected, format!("{vis_tag} {} (#{})", ent.name, ent.id))
            .clicked()
        {
            *selected_entity = Some(idx);
            *selected_light = None;
        }
    }

    ui.add_space(10.0);
    ui.label(RichText::new("Directional Lights (max 3)").strong().color(Color32::from_rgb(255, 215, 130)));
    for (idx, light) in project.scene.lights.iter().enumerate() {
        let selected = *selected_light == Some(idx);
        let tag = if light.enabled { "[ON]" } else { "[OFF]" };
        if ui
            .selectable_label(selected, format!("{tag} {}", light.name))
            .clicked()
        {
            *selected_light = Some(idx);
            *selected_entity = None;
        }
    }
}

pub fn show_inspector(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    selected_entity: Option<usize>,
    selected_light: Option<usize>,
    inspector_snapshot: &mut Option<SceneSnapshot>,
) {
    let before = project.scene.clone();
    let pointer_down = ui.ctx().input(|i| i.pointer.any_down());
    show_inspector_body(ui, project, selected_entity, selected_light);

    // Record clean Undo snapshot at the start of any drag/edit instead of flooding history every frame
    if project.scene != before && inspector_snapshot.is_none() {
        *inspector_snapshot = Some(before);
    }
    if !pointer_down {
        if let Some(prev) = inspector_snapshot.take() {
            if prev != project.scene {
                let latest = project.scene.clone();
                project.scene = prev;
                project.push_undo_snapshot();
                project.scene = latest;
            }
        }
    }
}

fn show_inspector_body(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    selected_entity: Option<usize>,
    selected_light: Option<usize>,
) {
    if let Some(idx) = selected_entity {
        if let Some(ent) = project.scene.entities.get_mut(idx) {
            ui.heading(&ent.name);
            ui.horizontal(|ui| {
                ui.label("Name:");
                ui.text_edit_singleline(&mut ent.name);
            });
            ui.checkbox(&mut ent.visible, "Visible");
            ui.separator();

            ui.label(RichText::new("Transform (EE / VU1)").strong());
            egui::Grid::new("ent_transform").num_columns(4).show(ui, |ui| {
                ui.label("Pos");
                ui.add(egui::DragValue::new(&mut ent.position[0]).speed(0.05).prefix("X:"));
                ui.add(egui::DragValue::new(&mut ent.position[1]).speed(0.05).prefix("Y:"));
                ui.add(egui::DragValue::new(&mut ent.position[2]).speed(0.05).prefix("Z:"));
                ui.end_row();

                ui.label("Rot");
                ui.add(egui::DragValue::new(&mut ent.rotation_deg[0]).speed(1.0).prefix("X:"));
                ui.add(egui::DragValue::new(&mut ent.rotation_deg[1]).speed(1.0).prefix("Y:"));
                ui.add(egui::DragValue::new(&mut ent.rotation_deg[2]).speed(1.0).prefix("Z:"));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ui.label("Uniform Scale:");
                ui.add(egui::DragValue::new(&mut ent.scale).speed(0.02).range(0.05..=10.0));
                ui.label("Radius:");
                ui.add(egui::DragValue::new(&mut ent.bounding_radius).speed(0.05).range(0.1..=20.0));
            });

            ui.separator();
            ui.label(RichText::new("GS Material & Assets").strong());
            ui.horizontal(|ui| {
                ui.label("Mesh:");
                ui.text_edit_singleline(&mut ent.mesh_asset);
            });
            ui.horizontal(|ui| {
                ui.label("Texture:");
                ui.text_edit_singleline(&mut ent.texture_asset);
            });
            ui.horizontal(|ui| {
                ui.label("Gouraud Tint:");
                ui.color_edit_button_srgb(&mut ent.tint);
            });
            return;
        }
    }

    if let Some(idx) = selected_light {
        if let Some(light) = project.scene.lights.get_mut(idx) {
            ui.heading(&light.name);
            ui.checkbox(&mut light.enabled, "Enabled");
            ui.horizontal(|ui| {
                ui.label("Dir:");
                ui.add(egui::DragValue::new(&mut light.direction[0]).speed(0.05).prefix("X:"));
                ui.add(egui::DragValue::new(&mut light.direction[1]).speed(0.05).prefix("Y:"));
                ui.add(egui::DragValue::new(&mut light.direction[2]).speed(0.05).prefix("Z:"));
            });
            ui.horizontal(|ui| {
                ui.label("Intensity:");
                ui.add(egui::Slider::new(&mut light.intensity, 0.0..=2.0));
            });
            ui.horizontal(|ui| {
                ui.label("Color:");
                ui.color_edit_button_srgb(&mut light.color);
            });
            return;
        }
    }

    ui.heading("Scene Environment");
    ui.horizontal(|ui| {
        ui.label("GS Clear Color:");
        ui.color_edit_button_srgb(&mut project.scene.clear_color);
    });
    ui.horizontal(|ui| {
        ui.label("Ambient RGB:");
        ui.add(egui::DragValue::new(&mut project.scene.ambient_rgb[0]).speed(0.01).range(0.0..=1.0).prefix("R:"));
        ui.add(egui::DragValue::new(&mut project.scene.ambient_rgb[1]).speed(0.01).range(0.0..=1.0).prefix("G:"));
        ui.add(egui::DragValue::new(&mut project.scene.ambient_rgb[2]).speed(0.01).range(0.0..=1.0).prefix("B:"));
    });
    ui.separator();
    ui.weak("Select an entity or light in the Hierarchy or 3D Viewport to inspect.");
}

pub fn show_asset_browser(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    cook_ui: &mut AssetCookerUiState,
    logs: &mut Vec<String>,
) {
    ui.heading("Offline Asset Cooker (ps2-cooker)");
    ui.horizontal(|ui| {
        ui.label("Input:");
        ui.text_edit_singleline(&mut cook_ui.input_path);
        ui.label("Output:");
        ui.text_edit_singleline(&mut cook_ui.output_path);
    });
    ui.horizontal(|ui| {
        ui.label("Tex PSM:");
        egui::ComboBox::from_id_salt("cook_psm")
            .selected_text(&cook_ui.tex_psm)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut cook_ui.tex_psm, "psmt8".into(), "psmt8 (8-bit CLUT)");
                ui.selectable_value(&mut cook_ui.tex_psm, "psmt4".into(), "psmt4 (4-bit CLUT)");
                ui.selectable_value(&mut cook_ui.tex_psm, "psmct32".into(), "psmct32 (32-bit)");
            });
        if ui.button("Cook PNG -> .ps2tex").clicked() {
            let res = run_cook_tex(
                &PathBuf::from(&cook_ui.input_path),
                &PathBuf::from(&cook_ui.output_path),
                &cook_ui.tex_psm,
            );
            logs.push(match res {
                Ok(m) => format!("[COOK OK] {m}"),
                Err(e) => format!("[COOK ERR] {e}"),
            });
        }
        if ui.button("Cook GLB -> .ps2mesh").clicked() {
            let res = run_cook_mesh(
                &PathBuf::from(&cook_ui.input_path),
                &PathBuf::from(&cook_ui.output_path),
            );
            logs.push(match res {
                Ok(m) => format!("[COOK OK] {m}"),
                Err(e) => format!("[COOK ERR] {e}"),
            });
        }
        if ui.button("Cook WAV -> .vag").clicked() {
            let res = run_cook_audio(
                &PathBuf::from(&cook_ui.input_path),
                &PathBuf::from(&cook_ui.output_path),
                false,
            );
            logs.push(match res {
                Ok(m) => format!("[COOK OK] {m}"),
                Err(e) => format!("[COOK ERR] {e}"),
            });
        }
    });

    ui.separator();
    ui.heading("VRAM Resident Texture Budget");
    ui.horizontal(|ui| {
        ui.label("Name:");
        ui.text_edit_singleline(&mut cook_ui.new_tex_name);
        egui::ComboBox::from_id_salt("vram_tex_size")
            .selected_text(format!("{}x{}", cook_ui.new_tex_size, cook_ui.new_tex_size))
            .show_ui(ui, |ui| {
                for sz in [64u16, 128, 256, 512] {
                    ui.selectable_value(&mut cook_ui.new_tex_size, sz, format!("{sz}x{sz}"));
                }
            });
        if ui.button("+ Add PSMT8 to VRAM Map").clicked() {
            project.vram_textures.push(VramTextureEntry {
                name: cook_ui.new_tex_name.clone(),
                width: cook_ui.new_tex_size,
                height: cook_ui.new_tex_size,
                psm: PixelStorageMode::Psmt8,
                clut_entries: 256,
            });
        }
    });
}

pub fn show_console(
    ui: &mut egui::Ui,
    doctor_items: &[CheckItem],
    logs: &mut Vec<String>,
    refresh_doctor: &mut bool,
) {
    ui.horizontal(|ui| {
        if ui.button("Re-run Toolchain Doctor").clicked() {
            *refresh_doctor = true;
        }
        if ui.button("Clear Logs").clicked() {
            logs.clear();
        }
    });
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        for item in doctor_items {
            let color = if item.ok {
                Color32::from_rgb(90, 235, 145)
            } else {
                Color32::from_rgb(255, 195, 75)
            };
            ui.label(RichText::new(format!("[{}] {}", if item.ok { "OK" } else { "WARN" }, item.name)).color(color));
        }
    });
    ui.separator();
    egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
        for line in logs.iter() {
            let color = if line.contains("ERR") || line.contains("error") {
                Color32::from_rgb(255, 115, 115)
            } else if line.contains("PASS") || line.contains("OK") {
                Color32::from_rgb(115, 240, 165)
            } else {
                Color32::from_rgb(205, 218, 238)
            };
            ui.label(RichText::new(line).monospace().size(11.5).color(color));
        }
    });
}
