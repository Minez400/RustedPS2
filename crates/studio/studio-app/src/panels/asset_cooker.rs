//! Separated manual Asset Cooker & VRAM simulator sub-view inside the `Files` browser.

use std::path::Path;

use eframe::egui;
use ps2_cli::cook_cmd::{run_cook_audio, run_cook_font, run_cook_mesh, run_cook_tex};
use ps2_cooker::pipeline::{cook_project_assets, PipelineOptions};
use ps2_formats::PixelStorageMode;
use studio_core::project::{StudioProject, VramTextureEntry};

use crate::panels::assets::AssetBrowserState;

pub fn show_asset_cooker_tools(
    ui: &mut egui::Ui,
    root: &Path,
    project: &mut StudioProject,
    cook_ui: &mut AssetBrowserState,
    logs: &mut Vec<String>,
) {
    ui.horizontal_wrapped(|ui| {
        if ui.button("Cook All -> data.rpak").clicked() {
            match cook_project_assets(root, PipelineOptions::default()) {
                Ok(rep) => {
                    logs.push(format!(
                        "[COOK OK] {} assets ({} cooked, {} cached) -> {}",
                        rep.total_assets,
                        rep.cooked_count,
                        rep.reused_count,
                        rep.rpak_path.display()
                    ));
                    cook_ui.rescan(root);
                }
                Err(e) => logs.push(format!("[COOK ERR] {e}")),
            }
        }
        ui.separator();
        ui.label("VRAM Entry:");
        ui.add(egui::TextEdit::singleline(&mut cook_ui.new_tex_name).desired_width(135.0));
        egui::ComboBox::from_id_salt("vram_tex_size")
            .selected_text(format!("{}x{}", cook_ui.new_tex_size, cook_ui.new_tex_size))
            .show_ui(ui, |ui| {
                for sz in [64u16, 128, 256, 512] {
                    ui.selectable_value(&mut cook_ui.new_tex_size, sz, format!("{sz}x{sz}"));
                }
            });
        if ui.button("+ Add VRAM Entry").clicked() {
            project.vram_textures.push(VramTextureEntry {
                name: cook_ui.new_tex_name.clone(),
                width: cook_ui.new_tex_size,
                height: cook_ui.new_tex_size,
                psm: PixelStorageMode::Psmt8,
                clut_entries: 256,
            });
        }
    });

    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.label("In:");
        ui.add(egui::TextEdit::singleline(&mut cook_ui.input_path).desired_width(135.0));
        ui.label("Out:");
        ui.add(egui::TextEdit::singleline(&mut cook_ui.output_path).desired_width(150.0));
        egui::ComboBox::from_id_salt("cook_psm")
            .selected_text(&cook_ui.tex_psm)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut cook_ui.tex_psm, "psmt8".into(), "psmt8");
                ui.selectable_value(&mut cook_ui.tex_psm, "psmt4".into(), "psmt4");
                ui.selectable_value(&mut cook_ui.tex_psm, "psmct32".into(), "psmct32");
            });
        if ui.button("PNG->Tex").clicked() {
            let res = run_cook_tex(
                &root.join(&cook_ui.input_path),
                &root.join(&cook_ui.output_path),
                &cook_ui.tex_psm,
            );
            logs.push(res.map_or_else(|e| format!("[COOK ERR] {e}"), |m| format!("[COOK OK] {m}")));
            cook_ui.rescan(root);
        }
        if ui.button("TTF->Font").clicked() {
            let res = run_cook_font(
                &root.join(&cook_ui.input_path),
                &root.join(&cook_ui.output_path),
                cook_ui.font_height,
            );
            logs.push(res.map_or_else(|e| format!("[COOK ERR] {e}"), |m| format!("[COOK OK] {m}")));
            cook_ui.rescan(root);
        }
        if ui.button("GLB->Mesh").clicked() {
            let res = run_cook_mesh(&root.join(&cook_ui.input_path), &root.join(&cook_ui.output_path));
            logs.push(res.map_or_else(|e| format!("[COOK ERR] {e}"), |m| format!("[COOK OK] {m}")));
            cook_ui.rescan(root);
        }
        if ui.button("WAV->VAG").clicked() {
            let res = run_cook_audio(
                &root.join(&cook_ui.input_path),
                &root.join(&cook_ui.output_path),
                false,
            );
            logs.push(res.map_or_else(|e| format!("[COOK ERR] {e}"), |m| format!("[COOK OK] {m}")));
            cook_ui.rescan(root);
        }
    });
}
