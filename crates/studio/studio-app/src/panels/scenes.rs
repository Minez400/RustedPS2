//! Pyrite64-style `Scene` tab: scene list (`+ Scene`), quick `Settings` & `Framebuffer` cards.

use eframe::egui::{self, RichText};
use studio_core::project::StudioProject;
use studio_core::settings::{EeRamProfile, Resolution};

use crate::theme::{show_pyrite_card, PYRITE_ACCENT_BLUE};

#[derive(Default)]
pub struct ScenesPanelState {
    pub new_scene_name: String,
}

const SCENE_RESOLUTIONS: [(Resolution, &str); 5] = [
    (Resolution::Ntsc320x224, "320x224 NTSC"),
    (Resolution::Ntsc512x448, "512x448 NTSC"),
    (Resolution::Ntsc640x448, "640x448 NTSC"),
    (Resolution::Ntsc640x448Progressive, "640x448p DTV"),
    (Resolution::Pal640x512, "640x512 PAL"),
];

pub fn show_scenes_panel(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    state: &mut ScenesPanelState,
    selected_entity: &mut Option<usize>,
    selected_light: &mut Option<usize>,
) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        show_pyrite_card(ui, "scene_settings_card", "Settings", true, |ui| {
            let cur_name = project.active_scene_name().to_string();
            ui.horizontal(|ui| {
                ui.label("Title ID:");
                ui.text_edit_singleline(&mut project.settings.title_id);
            });
            ui.horizontal(|ui| {
                ui.label("EE RAM:");
                egui::ComboBox::from_id_salt("scene_ee_ram")
                    .selected_text(format!("{} MB", project.settings.ee_ram_profile.total_mb()))
                    .show_ui(ui, |ui| {
                        for p in EeRamProfile::ALL {
                            ui.selectable_value(&mut project.settings.ee_ram_profile, p, p.label());
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.label("Start:");
                egui::ComboBox::from_id_salt("scene_init_combo")
                    .selected_text(&project.settings.initial_scene)
                    .show_ui(ui, |ui| {
                        for s in &project.scenes {
                            ui.selectable_value(
                                &mut project.settings.initial_scene,
                                s.name.clone(),
                                &s.name,
                            );
                        }
                    });
            });
            ui.weak(format!("Active Scene: {cur_name}"));
        });

        show_pyrite_card(ui, "scene_fb_card", "Framebuffer (GS)", true, |ui| {
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label("Video:");
                let cur_label = SCENE_RESOLUTIONS
                    .iter()
                    .find(|&&(r, _)| r == project.settings.default_resolution)
                    .map(|&(_, l)| l)
                    .unwrap_or("Custom");
                egui::ComboBox::from_id_salt("scene_res_combo")
                    .selected_text(cur_label)
                    .show_ui(ui, |ui| {
                        for &(r, label) in &SCENE_RESOLUTIONS {
                            if ui
                                .selectable_value(&mut project.settings.default_resolution, r, label)
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
            });
            if ui.checkbox(&mut project.settings.fb_16bit, "16-bit (PSMCT16S)").changed() {
                changed = true;
            }
            ui.checkbox(&mut project.settings.flicker_filter, "Flicker Filter");
            ui.horizontal(|ui| {
                ui.label("Clear Color:");
                ui.color_edit_button_srgb(&mut project.scene.clear_color);
            });
            if changed {
                project.apply_settings_to_flags();
            }
        });

        show_pyrite_card(ui, "scene_list_card", "Project Scenes", true, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.new_scene_name)
                        .hint_text("Scene_Name")
                        .desired_width(105.0),
                );
                if ui.button("+ Scene").clicked() {
                    let idx = project.add_scene(&state.new_scene_name);
                    state.new_scene_name.clear();
                    if project.switch_scene(idx) {
                        *selected_entity = None;
                        *selected_light = None;
                    }
                }
            });
            ui.separator();

            for idx in 0..project.scenes.len() {
                let name = project.scenes[idx].name.clone();
                let active = project.active_scene_index == idx;
                let is_initial = project.settings.initial_scene == name;
                let label = if is_initial {
                    format!("* {name} [Start]")
                } else {
                    format!("  {name}")
                };
                let text = if active {
                    RichText::new(label).strong().color(PYRITE_ACCENT_BLUE)
                } else {
                    RichText::new(label)
                };
                if ui.selectable_label(active, text).clicked() && !active && project.switch_scene(idx) {
                    *selected_entity = (!project.scene.entities.is_empty()).then_some(0);
                    *selected_light = None;
                }
            }
        });
    });
}
