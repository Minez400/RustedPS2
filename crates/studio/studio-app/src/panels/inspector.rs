//! Pyrite64-style `Object` (collapsible component cards + `+ Add Component`)
//! and `Asset` (dedicated texture/font/mesh preview) inspectors.

use eframe::egui::{self, Color32, RichText, Vec2};
use studio_core::project::{SceneSnapshot, StudioProject};
use studio_core::settings::ScriptParam;

use crate::panels::assets::AssetPreviewCache;
use crate::theme::{show_pyrite_card, PYRITE_BG_DARK, PYRITE_BORDER, PYRITE_TEXT_MUTED};

/// Pyrite64 `Object` tab inspector (`Transform`, `Model`, `Collision`, `Code` component cards).
pub fn show_object_inspector(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    selected_entity: Option<usize>,
    selected_light: Option<usize>,
    inspector_snapshot: &mut Option<SceneSnapshot>,
) {
    let before = project.scene.clone();
    let pointer_down = ui.ctx().input(|i| i.pointer.any_down());

    egui::ScrollArea::vertical().show(ui, |ui| {
        draw_object_inspector_body(ui, project, selected_entity, selected_light);
    });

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

/// Pyrite64 `Asset` tab inspector (selected file preview from `Files`).
pub fn show_asset_inspector(ui: &mut egui::Ui, preview: &mut AssetPreviewCache) {
    let Some(path) = &preview.selected_path else {
        ui.weak("Select a PNG, PS2TEX, PS2FONT, PS2MESH or audio asset in 'Files' to preview.");
        return;
    };
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Asset")
        .to_string();

    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("File: {name}")).strong().size(13.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Clear").clicked() {
                preview.clear();
            }
        });
    });
    ui.separator();

    show_pyrite_card(ui, "asset_settings_card", "Settings & Metadata", true, |ui| {
        ui.label(
            RichText::new(&preview.summary)
                .monospace()
                .size(11.5)
                .color(Color32::from_rgb(130, 225, 255)),
        );
        ui.weak(format!("Disk size: {} bytes", preview.size_bytes));
    });

    show_pyrite_card(ui, "asset_preview_card", "Preview", true, |ui| {
        if let Some(tex) = &preview.texture {
            let max_side = (ui.available_width() - 12.0).clamp(110.0, 240.0);
            let (rw, rh) = (
                preview.dimensions.0.max(1) as f32,
                preview.dimensions.1.max(1) as f32,
            );
            let scale = (max_side / rw).min(max_side / rh).min(8.0);
            let size = Vec2::new(rw * scale, rh * scale);
            egui::Frame::NONE
                .fill(PYRITE_BG_DARK)
                .stroke(egui::Stroke::new(1.0_f32, PYRITE_BORDER))
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.add(egui::Image::new((tex.id(), size)));
                });
        } else if let Some(note) = &preview.info_note {
            ui.label(RichText::new(note).color(PYRITE_TEXT_MUTED));
        }
    });
}

fn draw_object_inspector_body(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    selected_entity: Option<usize>,
    selected_light: Option<usize>,
) {
    let layer_names = project.settings.collision_layers.clone();

    if let Some(idx) = selected_entity {
        if let Some(ent) = project.scene.entities.get_mut(idx) {
            ui.horizontal(|ui| {
                ui.label("Name:");
                ui.text_edit_singleline(&mut ent.name);
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("ID: #{}", ent.id)).monospace().color(PYRITE_TEXT_MUTED));
                ui.checkbox(&mut ent.visible, "Visible");
            });
            ui.add_space(4.0);

            show_pyrite_card(ui, "comp_transform", "Transform (EE / VU1)", true, |ui| {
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
            });

            show_pyrite_card(ui, "comp_model", "Model & GS Material", true, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Mesh:");
                    ui.text_edit_singleline(&mut ent.mesh_asset);
                });
                ui.horizontal(|ui| {
                    ui.label("Texture:");
                    ui.text_edit_singleline(&mut ent.texture_asset);
                });
                ui.horizontal(|ui| {
                    ui.label("Draw-Layer:");
                    let cur = (ent.layer & 0x07) as usize;
                    egui::ComboBox::from_id_salt("entity_layer_combo")
                        .selected_text(&layer_names[cur])
                        .show_ui(ui, |ui| {
                            for (i, name) in layer_names.iter().enumerate() {
                                ui.selectable_value(&mut ent.layer, i as u8, name);
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("Gouraud Tint:");
                    ui.color_edit_button_srgb(&mut ent.tint);
                });
            });

            show_pyrite_card(ui, "comp_collision", "Collision Mask", false, |ui| {
                ui.horizontal_wrapped(|ui| {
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
            });

            if let Some(script) = ent.script_asset.clone() {
                show_pyrite_card(ui, "comp_code", "Code (Rust Script)", true, |ui| {
                    let mut script_edit = script;
                    ui.horizontal(|ui| {
                        ui.label("Script:");
                        if ui.text_edit_singleline(&mut script_edit).changed() {
                            ent.script_asset = Some(script_edit.trim().to_string());
                        }
                        if ui.small_button("x").on_hover_text("Remove Code Component").clicked() {
                            ent.script_asset = None;
                        }
                    });
                    let mut remove_idx: Option<usize> = None;
                    for (p_idx, param) in ent.script_params.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut param.name).desired_width(80.0));
                            ui.label("=");
                            ui.add(egui::TextEdit::singleline(&mut param.value).desired_width(70.0));
                            if ui.small_button("x").clicked() {
                                remove_idx = Some(p_idx);
                            }
                        });
                    }
                    if let Some(rm) = remove_idx {
                        ent.script_params.remove(rm);
                    }
                    if ui.small_button("+ Param").clicked() {
                        ent.script_params.push(ScriptParam {
                            name: "speed".into(),
                            value: "1.0".into(),
                        });
                    }
                });
            }

            ui.menu_button("+ Add Component", |ui| {
                if ui.button("Code (Rust Script)").clicked() {
                    if ent.script_asset.is_none() {
                        ent.script_asset = Some("src/scripts/entity_logic.rs".into());
                    }
                    ui.close();
                }
                if ui.button("Reset Scale (1.0)").clicked() {
                    ent.scale = 1.0;
                    ui.close();
                }
            });
            return;
        }
    }

    if let Some(idx) = selected_light {
        if let Some(light) = project.scene.lights.get_mut(idx) {
            show_pyrite_card(ui, "light_card", &format!("Light: {}", light.name), true, |ui| {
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
            });
            return;
        }
    }

    show_pyrite_card(ui, "env_card", "Scene Environment", true, |ui| {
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
    });
    ui.weak("Select an entity in Graph/Viewport or click an asset in Files.");
}
