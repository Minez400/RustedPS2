//! Project-wide PS2 hardware configuration panel (Resolution, 16-bit FB+Z, Title ID, Collision Layers).

use std::fs;

use eframe::egui::{self, Color32, RichText};
use studio_core::project::StudioProject;
use studio_core::settings::Resolution;

const ALL_RESOLUTIONS: [Resolution; 5] = [
    Resolution::Ntsc320x224,
    Resolution::Ntsc512x448,
    Resolution::Ntsc640x448,
    Resolution::Ntsc640x448Progressive,
    Resolution::Pal640x512,
];

fn resolution_label(r: Resolution) -> &'static str {
    match r {
        Resolution::Ntsc320x224 => "320x224 NTSC NI (Minimal VRAM / Pixel Art)",
        Resolution::Ntsc512x448 => "512x448 NTSC Interlaced",
        Resolution::Ntsc640x448 => "640x448 NTSC Interlaced (Standard)",
        Resolution::Ntsc640x448Progressive => "640x448 DTV 480p Progressive",
        Resolution::Pal640x512 => "640x512 PAL 50Hz",
    }
}

pub fn show_project_settings(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    logs: &mut Vec<String>,
) {
    ui.heading("Project Settings (PlayStation 2)");
    ui.separator();

    let mut changed = false;
    egui::Grid::new("proj_settings_grid")
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            ui.label("Title ID (SYSTEM.CNF):");
            ui.text_edit_singleline(&mut project.settings.title_id);
            ui.end_row();

            ui.label("Initial Scene:");
            egui::ComboBox::from_id_salt("settings_init_scene")
                .selected_text(&project.settings.initial_scene)
                .show_ui(ui, |ui| {
                    for s in &project.scenes {
                        ui.selectable_value(&mut project.settings.initial_scene, s.name.clone(), &s.name);
                    }
                });
            ui.end_row();

            ui.label("Default Resolution:");
            egui::ComboBox::from_id_salt("settings_default_res")
                .selected_text(resolution_label(project.settings.default_resolution))
                .show_ui(ui, |ui| {
                    for r in ALL_RESOLUTIONS {
                        if ui
                            .selectable_value(&mut project.settings.default_resolution, r, resolution_label(r))
                            .changed()
                        {
                            changed = true;
                        }
                    }
                });
            ui.end_row();
        });

    if ui
        .checkbox(
            &mut project.settings.fb_16bit,
            "Use 16-bit Framebuffer + Z-Buffer (PSMCT16S/PSMZ16S — frees ~1.68 MB VRAM)",
        )
        .changed()
    {
        changed = true;
    }
    ui.checkbox(
        &mut project.settings.flicker_filter,
        "CRTC Flicker Filter (Interlaced CRT smoothing)",
    );

    if changed {
        project.apply_settings_to_flags();
    }

    ui.add_space(8.0);
    ui.label(
        RichText::new("Collision Layers (8-bit Mask)")
            .strong()
            .color(Color32::from_rgb(130, 210, 255)),
    );
    egui::Grid::new("collision_layers_grid").num_columns(2).show(ui, |ui| {
        for (i, layer) in project.settings.collision_layers.iter_mut().enumerate() {
            ui.label(format!("Layer {i} (bit {}):", 1u8 << i));
            ui.text_edit_singleline(layer);
            ui.end_row();
        }
    });

    ui.separator();
    if ui.button("Write rps2.toml").clicked() {
        if let Some(root) = project.manifest_path.parent() {
            let vmode = if project.video_mode_pal { "pal" } else { "ntsc" };
            let (w, h) = project.settings.default_resolution.dimensions();
            let toml = format!(
                "[project]\nname = \"{}\"\nvideo_mode = \"{vmode}\"\ntitle_id = \"{}\"\ninitial_scene = \"{}\"\nresolution = \"{w}x{h}\"\nfb_16bit = {}\nflicker_filter = {}\n",
                project.name,
                project.settings.title_id,
                project.settings.initial_scene,
                project.settings.fb_16bit,
                project.settings.flicker_filter,
            );
            let out = root.join("rps2.toml");
            match fs::write(&out, toml) {
                Ok(()) => logs.push(format!("[OK] Saved {}", out.display())),
                Err(e) => logs.push(format!("[ERR] Failed writing {}: {e}", out.display())),
            }
        }
    }
}
