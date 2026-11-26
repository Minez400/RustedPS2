//! Pyrite64-style `Layers` inspector panel managing PS2 8-bit render/collision layers (`L0..L7`).

use eframe::egui::{self, RichText};
use studio_core::project::StudioProject;

use crate::theme::{show_pyrite_card, PYRITE_ACCENT_BLUE, PYRITE_TEXT_MUTED};

pub fn show_layers_panel(ui: &mut egui::Ui, project: &mut StudioProject) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("Render Mask: 0x{:02X}", project.layer_visibility_mask))
                .monospace()
                .size(11.5)
                .color(PYRITE_ACCENT_BLUE),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Show All").clicked() {
                project.layer_visibility_mask = 0xFF;
            }
        });
    });
    ui.separator();

    egui::ScrollArea::vertical().show(ui, |ui| {
        for bit in 0u8..8 {
            let count = project
                .scene
                .entities
                .iter()
                .filter(|e| (e.layer & 0x07) == bit)
                .count();
            let title = format!("{bit} - {} ({count})", project.settings.collision_layers[bit as usize]);
            let id_salt = format!("layer_card_{bit}");
            show_pyrite_card(ui, &id_salt, &title, bit < 4, |ui| {
                ui.horizontal(|ui| {
                    let mut vis = project.is_layer_visible(bit);
                    if ui.checkbox(&mut vis, "Viewport Visible").changed() {
                        project.set_layer_visible(bit, vis);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("bit 0x{:02X}", 1u8 << bit))
                                .monospace()
                                .size(11.0)
                                .color(PYRITE_TEXT_MUTED),
                        );
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Name:");
                    ui.text_edit_singleline(&mut project.settings.collision_layers[bit as usize]);
                });
            });
        }
    });
}
