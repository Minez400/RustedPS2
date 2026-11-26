//! Project Asset Browser (`assets/` & `target/cooked/`), visual preview loader, and cooker actions.

use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, RichText};
use ps2_cli::cook_cmd::{run_cook_audio, run_cook_font, run_cook_mesh, run_cook_tex};
use ps2_cooker::pipeline::{cook_project_assets, PipelineOptions};
use ps2_cooker::preview::decode_asset_preview_file;
use ps2_formats::PixelStorageMode;
use studio_core::project::{StudioProject, VramTextureEntry};

#[derive(Clone, Debug)]
pub struct ScannedAsset {
    pub label: String,
    pub category: &'static str,
    pub path: PathBuf,
    pub size_bytes: u64,
}

#[derive(Default)]
pub struct AssetPreviewCache {
    pub selected_path: Option<PathBuf>,
    pub summary: String,
    pub dimensions: (u16, u16),
    pub size_bytes: u64,
    pub texture: Option<egui::TextureHandle>,
    pub info_note: Option<String>,
}

impl AssetPreviewCache {
    pub fn select_and_decode(&mut self, ctx: &egui::Context, path: &Path) {
        self.selected_path = Some(path.to_path_buf());
        self.size_bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        match decode_asset_preview_file(path) {
            Ok(decoded) => {
                let img = egui::ColorImage::from_rgba_unmultiplied(
                    [decoded.width as usize, decoded.height as usize],
                    &decoded.rgba,
                );
                let tex = ctx.load_texture(
                    format!("asset_preview:{}", path.display()),
                    img,
                    egui::TextureOptions::NEAREST,
                );
                self.dimensions = (decoded.width, decoded.height);
                self.summary = decoded.summary;
                self.texture = Some(tex);
                self.info_note = None;
            }
            Err(note) => {
                self.texture = None;
                self.dimensions = (0, 0);
                self.summary = format!(
                    "{} ({} bytes)",
                    path.file_name().and_then(|s| s.to_str()).unwrap_or("asset"),
                    self.size_bytes
                );
                self.info_note = Some(note);
            }
        }
    }

    pub fn clear(&mut self) {
        self.selected_path = None;
        self.texture = None;
        self.info_note = None;
    }
}

pub struct AssetBrowserState {
    pub input_path: String,
    pub output_path: String,
    pub tex_psm: String,
    pub font_height: u16,
    pub new_tex_name: String,
    pub new_tex_size: u16,
    pub scanned_root: Option<PathBuf>,
    pub scanned_items: Vec<ScannedAsset>,
}

impl Default for AssetBrowserState {
    fn default() -> Self {
        Self {
            input_path: "assets/hero.png".into(),
            output_path: "target/cooked/hero.ps2tex".into(),
            tex_psm: "psmt8".into(),
            font_height: 20,
            new_tex_name: "level_diffuse.ps2tex".into(),
            new_tex_size: 128,
            scanned_root: None,
            scanned_items: Vec::new(),
        }
    }
}

impl AssetBrowserState {
    pub fn rescan(&mut self, project_root: &Path) {
        self.scanned_root = Some(project_root.to_path_buf());
        self.scanned_items.clear();
        for sub in ["assets", "target/cooked"] {
            let dir = project_root.join(sub);
            collect_dir(&dir, sub, &mut self.scanned_items);
        }
    }
}

fn collect_dir(dir: &Path, prefix: &str, out: &mut Vec<ScannedAsset>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if path.is_dir() {
            if name != "cache" {
                collect_dir(&path, &format!("{prefix}/{name}"), out);
            }
            continue;
        }
        if name.starts_with('.') {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let cat = match ext.as_str() {
            "png" | "jpg" | "jpeg" | "bmp" | "tga" | "ps2tex" => "[IMG]",
            "ttf" | "otf" | "ps2font" => "[FONT]",
            "glb" | "gltf" | "ps2mesh" => "[3D]",
            "wav" | "vag" => "[AUDIO]",
            "rpak" => "[RPAK]",
            _ => "[FILE]",
        };
        let size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        out.push(ScannedAsset {
            label: format!("{prefix}/{name}"),
            category: cat,
            path,
            size_bytes,
        });
    }
}

pub fn show_assets_browser(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    cook_ui: &mut AssetBrowserState,
    preview: &mut AssetPreviewCache,
    logs: &mut Vec<String>,
) {
    let root = project
        .manifest_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    if cook_ui.scanned_root.as_deref() != Some(root.as_path()) {
        cook_ui.rescan(&root);
    }

    ui.horizontal_wrapped(|ui| {
        ui.heading("Assets & Cooker");
        ui.separator();
        if ui.button("Refresh").clicked() {
            cook_ui.rescan(&root);
        }
        if ui.button("Cook All -> data.rpak").clicked() {
            match cook_project_assets(&root, PipelineOptions::default()) {
                Ok(rep) => {
                    logs.push(format!(
                        "[COOK OK] {} assets ({} cooked, {} cached) -> {}",
                        rep.total_assets,
                        rep.cooked_count,
                        rep.reused_count,
                        rep.rpak_path.display()
                    ));
                    cook_ui.rescan(&root);
                }
                Err(e) => logs.push(format!("[COOK ERR] {e}")),
            }
        }
        ui.separator();
        ui.label("VRAM Budget Test:");
        ui.text_edit_singleline(&mut cook_ui.new_tex_name);
        egui::ComboBox::from_id_salt("vram_tex_size")
            .selected_text(format!("{}x{}", cook_ui.new_tex_size, cook_ui.new_tex_size))
            .show_ui(ui, |ui| {
                for sz in [64u16, 128, 256, 512] {
                    ui.selectable_value(&mut cook_ui.new_tex_size, sz, format!("{sz}x{sz}"));
                }
            });
        if ui.button("+ VRAM Entry").clicked() {
            project.vram_textures.push(VramTextureEntry {
                name: cook_ui.new_tex_name.clone(),
                width: cook_ui.new_tex_size,
                height: cook_ui.new_tex_size,
                psm: PixelStorageMode::Psmt8,
                clut_entries: 256,
            });
        }
    });

    ui.horizontal(|ui| {
        ui.label("In:");
        ui.add(egui::TextEdit::singleline(&mut cook_ui.input_path).desired_width(140.0));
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
            cook_ui.rescan(&root);
        }
        if ui.button("TTF->Font").clicked() {
            let res = run_cook_font(
                &root.join(&cook_ui.input_path),
                &root.join(&cook_ui.output_path),
                cook_ui.font_height,
            );
            logs.push(res.map_or_else(|e| format!("[COOK ERR] {e}"), |m| format!("[COOK OK] {m}")));
            cook_ui.rescan(&root);
        }
        if ui.button("GLB->Mesh").clicked() {
            let res = run_cook_mesh(&root.join(&cook_ui.input_path), &root.join(&cook_ui.output_path));
            logs.push(res.map_or_else(|e| format!("[COOK ERR] {e}"), |m| format!("[COOK OK] {m}")));
            cook_ui.rescan(&root);
        }
        if ui.button("WAV->VAG").clicked() {
            let res = run_cook_audio(
                &root.join(&cook_ui.input_path),
                &root.join(&cook_ui.output_path),
                false,
            );
            logs.push(res.map_or_else(|e| format!("[COOK ERR] {e}"), |m| format!("[COOK OK] {m}")));
            cook_ui.rescan(&root);
        }
    });
    ui.separator();

    egui::ScrollArea::vertical().show(ui, |ui| {
        if cook_ui.scanned_items.is_empty() {
            ui.weak(format!(
                "No files found yet under '{}'. Drop PNG, TTF, GLB, or WAV files into assets/ and click Cook All.",
                root.join("assets").display()
            ));
            return;
        }
        for item in &cook_ui.scanned_items {
            let is_sel = preview.selected_path.as_deref() == Some(item.path.as_path());
            let row = format!(
                "{} {} ({:.1} KB)",
                item.category,
                item.label,
                item.size_bytes as f32 / 1024.0
            );
            let label = RichText::new(row).color(if item.category == "[IMG]" || item.category == "[FONT]" {
                Color32::from_rgb(130, 230, 190)
            } else {
                Color32::from_rgb(195, 210, 230)
            });
            if ui.selectable_label(is_sel, label).clicked() {
                preview.select_and_decode(ui.ctx(), &item.path);
            }
        }
    });
}
