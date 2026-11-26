//! Build & Toolchain Log Console with ANSI escape stripping, Clear, Copy, and Save actions.

use std::fs;

use eframe::egui::{self, Color32, RichText};
use ps2_cli::doctor::CheckItem;
use studio_core::memory_budget::strip_ansi_codes;

pub fn show_log_console(
    ui: &mut egui::Ui,
    doctor_items: &[CheckItem],
    logs: &mut Vec<String>,
    refresh_doctor: &mut bool,
) {
    ui.horizontal_wrapped(|ui| {
        if ui.button("Re-run Doctor").clicked() {
            *refresh_doctor = true;
        }
        if ui.button("Clear").clicked() {
            logs.clear();
        }
        if ui.button("Copy (Clean)").clicked() {
            let clean: Vec<String> = logs.iter().map(|l| strip_ansi_codes(l)).collect();
            ui.ctx().copy_text(clean.join("\n"));
        }
        if ui.button("Save Log...").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Save Clean Studio Log")
                .set_file_name("rustedps2_build.log")
                .save_file()
            {
                let clean: Vec<String> = logs.iter().map(|l| strip_ansi_codes(l)).collect();
                if let Err(e) = fs::write(&path, clean.join("\n")) {
                    logs.push(format!("[ERR] Failed saving log '{}': {e}", path.display()));
                } else {
                    logs.push(format!("[OK] Saved clean log to {}", path.display()));
                }
            }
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
            ui.label(
                RichText::new(format!("[{}] {}", if item.ok { "OK" } else { "WARN" }, item.name))
                    .color(color),
            );
        }
    });
    ui.separator();

    egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
        for line in logs.iter() {
            let clean = strip_ansi_codes(line);
            let color = if clean.contains("ERR") || clean.contains("error") {
                Color32::from_rgb(255, 115, 115)
            } else if clean.contains("PASS") || clean.contains("OK") {
                Color32::from_rgb(115, 240, 165)
            } else {
                Color32::from_rgb(205, 218, 238)
            };
            ui.label(RichText::new(clean).monospace().size(11.5).color(color));
        }
    });
}
