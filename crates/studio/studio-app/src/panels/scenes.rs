//! Pyrite64-style `Scenes` list panel for multi-scene editing & active scene switching.

use eframe::egui::{self, Color32, RichText};
use studio_core::project::StudioProject;

#[derive(Default)]
pub struct ScenesPanelState {
    pub new_scene_name: String,
}

pub fn show_scenes_panel(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    state: &mut ScenesPanelState,
    selected_entity: &mut Option<usize>,
    selected_light: &mut Option<usize>,
) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.new_scene_name)
                .hint_text("Scene_Name")
                .desired_width(110.0),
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
            RichText::new(label).strong().color(Color32::from_rgb(115, 225, 255))
        } else {
            RichText::new(label)
        };
        if ui.selectable_label(active, text).clicked() && !active && project.switch_scene(idx) {
            *selected_entity = (!project.scene.entities.is_empty()).then_some(0);
            *selected_light = None;
        }
    }
}
