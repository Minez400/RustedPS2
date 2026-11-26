//! Contextual Inspector: Entity Transform + Script Component, Light, or Visual Asset Preview.

use eframe::egui::{self, Color32, RichText, Vec2};
use studio_core::project::{SceneSnapshot, StudioProject};
use studio_core::settings::ScriptParam;

use crate::panels::assets::AssetPreviewCache;

pub fn show_inspector(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    selected_entity: Option<usize>,
    selected_light: Option<usize>,
    preview: &mut AssetPreviewCache,
    inspector_snapshot: &mut Option<SceneSnapshot>,
) {
    if preview.selected_path.is_some() {
        show_asset_preview_inspector(ui, preview);
        return;
    }

    let before = project.scene.clone();
    let pointer_down = ui.ctx().input(|i| i.pointer.any_down());
    show_scene_item_inspector(ui, project, selected_entity, selected_light);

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

fn show_asset_preview_inspector(ui: &mut egui::Ui, preview: &mut AssetPreviewCache) {
    let name = preview
        .selected_path
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("Asset")
        .to_string();

    ui.horizontal(|ui| {
        ui.heading(&name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Close Preview").clicked() {
                preview.clear();
            }
        });
    });
    ui.separator();

    ui.label(
        RichText::new(&preview.summary)
            .monospace()
            .size(11.5)
            .color(Color32::from_rgb(130, 225, 255)),
    );
    ui.weak(format!("Disk size: {} bytes", preview.size_bytes));
    ui.add_space(6.0);

    if let Some(tex) = &preview.texture {
        let max_side = (ui.available_width() - 12.0).clamp(120.0, 260.0);
        let (rw, rh) = (
            preview.dimensions.0.max(1) as f32,
            preview.dimensions.1.max(1) as f32,
        );
        let scale = (max_side / rw).min(max_side / rh).min(8.0);
        let size = Vec2::new(rw * scale, rh * scale);
        egui::Frame::NONE
            .fill(Color32::from_rgb(22, 26, 34))
            .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(65, 85, 115)))
            .inner_margin(6.0)
            .show(ui, |ui| {
                ui.add(egui::Image::new((tex.id(), size)));
            });
    } else if let Some(note) = &preview.info_note {
        ui.weak(note);
    }
}

fn show_scene_item_inspector(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    selected_entity: Option<usize>,
    selected_light: Option<usize>,
) {
    let layer_names = project.settings.collision_layers.clone();
    if let Some(idx) = selected_entity {
        if let Some(ent) = project.scene.entities.get_mut(idx) {
            ui.heading(&ent.name);
            ui.horizontal(|ui| {
                ui.label("Name:");
                ui.text_edit_singleline(&mut ent.name);
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut ent.visible, "Visible");
                let cur = (ent.layer & 0x07) as usize;
                egui::ComboBox::from_id_salt("entity_layer_combo")
                    .selected_text(format!("Layer: {}", layer_names[cur]))
                    .show_ui(ui, |ui| {
                        for (i, name) in layer_names.iter().enumerate() {
                            ui.selectable_value(&mut ent.layer, i as u8, name);
                        }
                    });
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Mask:");
                for (bit, name) in layer_names.iter().enumerate() {
                    let mask = 1u8 << bit;
                    let mut on = (ent.collision_mask & mask) != 0;
                    if ui
                        .toggle_value(&mut on, format!("L{bit}"))
                        .on_hover_text(name)
                        .changed()
                    {
                        ent.collision_mask ^= mask;
                    }
                }
                if ui.small_button("All").clicked() {
                    ent.collision_mask = 0xFF;
                }
                if ui.small_button("None").clicked() {
                    ent.collision_mask = 0;
                }
            });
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
                ui.label("Scale:");
                ui.add(egui::DragValue::new(&mut ent.scale).speed(0.02).range(0.05..=10.0));
                ui.label("Radius:");
                ui.add(egui::DragValue::new(&mut ent.bounding_radius).speed(0.05).range(0.1..=20.0));
            });

            ui.separator();
            ui.label(RichText::new("GS Material & Mesh").strong());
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

            ui.separator();
            ui.label(RichText::new("Script Component (#[ps2::script])").strong());
            let mut script_name = ent.script_asset.clone().unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label("Script:");
                if ui.text_edit_singleline(&mut script_name).changed() {
                    let clean = script_name.trim().to_string();
                    ent.script_asset = (!clean.is_empty()).then_some(clean);
                }
            });
            let mut remove_idx: Option<usize> = None;
            for (p_idx, param) in ent.script_params.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut param.name).desired_width(85.0));
                    ui.label("=");
                    ui.add(egui::TextEdit::singleline(&mut param.value).desired_width(75.0));
                    if ui.small_button("x").clicked() {
                        remove_idx = Some(p_idx);
                    }
                });
            }
            if let Some(rm) = remove_idx {
                ent.script_params.remove(rm);
            }
            if ui.small_button("+ Add Script Param").clicked() {
                ent.script_params.push(ScriptParam {
                    name: "speed".into(),
                    value: "1.0".into(),
                });
            }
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
    ui.weak("Click an entity/light in SceneGraph or any PNG/.ps2tex/.ps2font in Assets.");
}
