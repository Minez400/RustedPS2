//! Pyrite64-style `SceneGraph` panel listing scene entities and PS2 GS directional lights.

use eframe::egui::{self, Color32, RichText};
use studio_core::project::{EditorLight, StudioProject};

pub fn show_scene_graph(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    selected_entity: &mut Option<usize>,
    selected_light: &mut Option<usize>,
    clear_asset_preview: &mut bool,
) {
    ui.horizontal_wrapped(|ui| {
        if ui.button("+ Cube").clicked() {
            let idx = project.add_cube_entity();
            *selected_entity = Some(idx);
            *selected_light = None;
            *clear_asset_preview = true;
        }
        if project.scene.lights.len() < 3 && ui.button("+ Light").clicked() {
            project.push_undo_snapshot();
            let idx = project.scene.lights.len();
            project.scene.lights.push(EditorLight {
                name: format!("Dir_Light_{}", idx + 1),
                direction: [0.3, 0.8, 0.4],
                intensity: 0.6,
                color: [255, 240, 220],
                enabled: true,
            });
            *selected_light = Some(idx);
            *selected_entity = None;
            *clear_asset_preview = true;
        }
        if let Some(idx) = *selected_entity {
            if ui.button("Delete").clicked() && project.remove_entity(idx) {
                *selected_entity = None;
            }
        }
    });
    ui.separator();

    ui.label(
        RichText::new("Entities")
            .strong()
            .color(Color32::from_rgb(130, 210, 255)),
    );
    for (idx, ent) in project.scene.entities.iter().enumerate() {
        let selected = *selected_entity == Some(idx);
        let layer = ent.layer & 0x07;
        let vis_tag = if project.is_entity_viewport_visible(ent) {
            "[V]"
        } else {
            "[H]"
        };
        let script_tag = if ent.script_asset.is_some() { " [S]" } else { "" };
        if ui
            .selectable_label(
                selected,
                format!("{vis_tag}[L{layer}] {} (#{}){script_tag}", ent.name, ent.id),
            )
            .clicked()
        {
            *selected_entity = Some(idx);
            *selected_light = None;
            *clear_asset_preview = true;
        }
    }

    ui.add_space(8.0);
    ui.label(
        RichText::new("Directional Lights (GS Max 3)")
            .strong()
            .color(Color32::from_rgb(255, 215, 130)),
    );
    for (idx, light) in project.scene.lights.iter().enumerate() {
        let selected = *selected_light == Some(idx);
        let tag = if light.enabled { "[ON]" } else { "[OFF]" };
        if ui
            .selectable_label(selected, format!("{tag} {}", light.name))
            .clicked()
        {
            *selected_light = Some(idx);
            *selected_entity = None;
            *clear_asset_preview = true;
        }
    }
}
