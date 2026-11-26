//! Pyrite64-style `Files` browser: left category rail (`Scenes | Assets | Scripts | Cooker`),
//! live thumbnail tile grid, and manual asset cooker tools.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use ps2_cooker::preview::decode_asset_preview_file;
use studio_core::project::StudioProject;

use crate::panels::asset_cooker::show_asset_cooker_tools;
use crate::theme::{
    PYRITE_ACCENT_BLUE, PYRITE_ACCENT_GOLD, PYRITE_BG_DARK, PYRITE_BORDER, PYRITE_CARD_BG,
    PYRITE_CARD_HEADER, PYRITE_TEXT_BRIGHT, PYRITE_TEXT_MUTED,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileCategory {
    Scenes,
    #[default]
    Assets,
    Scripts,
    Cooker,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileBrowserAction {
    OpenedAsset,
    OpenScript(PathBuf),
    OpenScene(String),
}

#[derive(Clone, Debug)]
pub struct ScannedAsset {
    pub name: String,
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
    pub thumbnails: HashMap<PathBuf, Option<egui::TextureHandle>>,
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
                self.thumbnails.insert(path.to_path_buf(), Some(tex.clone()));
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

    pub fn thumbnail_for(&mut self, ctx: &egui::Context, path: &Path, cat: &str) -> Option<egui::TextureHandle> {
        if cat != "[IMG]" && cat != "[FONT]" {
            return None;
        }
        if let Some(cached) = self.thumbnails.get(path) {
            return cached.clone();
        }
        if self.thumbnails.len() > 64 {
            self.thumbnails.clear();
        }
        let loaded = decode_asset_preview_file(path).ok().map(|decoded| {
            let img = egui::ColorImage::from_rgba_unmultiplied(
                [decoded.width as usize, decoded.height as usize],
                &decoded.rgba,
            );
            ctx.load_texture(
                format!("asset_thumb:{}", path.display()),
                img,
                egui::TextureOptions::NEAREST,
            )
        });
        self.thumbnails.insert(path.to_path_buf(), loaded.clone());
        loaded
    }

    pub fn clear(&mut self) {
        self.selected_path = None;
        self.texture = None;
        self.info_note = None;
    }
}

pub struct AssetBrowserState {
    pub active_category: FileCategory,
    pub input_path: String,
    pub output_path: String,
    pub tex_psm: String,
    pub font_height: u16,
    pub new_tex_name: String,
    pub new_tex_size: u16,
    pub scanned_root: Option<PathBuf>,
    pub scanned_items: Vec<ScannedAsset>,
    pub scanned_scripts: Vec<ScannedAsset>,
}

impl Default for AssetBrowserState {
    fn default() -> Self {
        Self {
            active_category: FileCategory::Assets,
            input_path: "assets/hero.png".into(),
            output_path: "target/cooked/hero.ps2tex".into(),
            tex_psm: "psmt8".into(),
            font_height: 20,
            new_tex_name: "level_diffuse.ps2tex".into(),
            new_tex_size: 128,
            scanned_root: None,
            scanned_items: Vec::new(),
            scanned_scripts: Vec::new(),
        }
    }
}

impl AssetBrowserState {
    pub fn rescan(&mut self, project_root: &Path) {
        self.scanned_root = Some(project_root.to_path_buf());
        self.scanned_items.clear();
        self.scanned_scripts.clear();
        for sub in ["assets", "target/cooked"] {
            collect_dir(&project_root.join(sub), &mut self.scanned_items);
        }
        collect_dir(&project_root.join("src"), &mut self.scanned_scripts);
    }
}

fn collect_dir(dir: &Path, out: &mut Vec<ScannedAsset>) {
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
                collect_dir(&path, out);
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
            "rs" => "[RUST]",
            _ => "[FILE]",
        };
        let size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        out.push(ScannedAsset {
            name: name.to_string(),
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
) -> Option<FileBrowserAction> {
    let root = project
        .manifest_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    if cook_ui.scanned_root.as_deref() != Some(root.as_path()) {
        cook_ui.rescan(&root);
    }

    let mut action: Option<FileBrowserAction> = None;
    let total_h = ui.available_height().max(120.0);

    ui.horizontal_top(|ui| {
        // Left Pyrite64-style category rail
        egui::Frame::NONE
            .fill(PYRITE_BG_DARK)
            .stroke(Stroke::new(1.0_f32, PYRITE_BORDER))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ui.set_width(94.0);
                ui.set_min_height((total_h - 6.0).max(110.0));
                for (cat, label) in [
                    (FileCategory::Scenes, "Scenes"),
                    (FileCategory::Assets, "Assets"),
                    (FileCategory::Scripts, "Scripts"),
                    (FileCategory::Cooker, "Cooker"),
                ] {
                    let selected = cook_ui.active_category == cat;
                    if ui.selectable_label(selected, RichText::new(label).strong()).clicked() {
                        cook_ui.active_category = cat;
                    }
                }
                ui.separator();
                if ui.small_button("Refresh").clicked() {
                    cook_ui.rescan(&root);
                }
            });

        // Right content area
        egui::ScrollArea::vertical()
            .id_salt("files_browser_grid")
            .max_height(total_h)
            .show(ui, |ui| match cook_ui.active_category {
                FileCategory::Scenes => {
                    let tiles: Vec<(String, String, String, Option<egui::TextureHandle>)> = project
                        .scenes
                        .iter()
                        .map(|s| (s.name.clone(), s.name.clone(), "[SCENE]".into(), None))
                        .collect();
                    let active = project.active_scene_name().to_string();
                    if let Some(clicked_idx) =
                        draw_tile_grid(ui, &tiles, |i| tiles[i].0 == active)
                    {
                        action = Some(FileBrowserAction::OpenScene(tiles[clicked_idx].0.clone()));
                    }
                }
                FileCategory::Assets => {
                    if cook_ui.scanned_items.is_empty() {
                        ui.weak(format!(
                            "No assets yet under '{}'. Add PNG/TTF/GLB/WAV into assets/ and Cook.",
                            root.join("assets").display()
                        ));
                        return;
                    }
                    let tiles: Vec<(String, String, String, Option<egui::TextureHandle>)> = cook_ui
                        .scanned_items
                        .iter()
                        .map(|item| {
                            let tex = preview.thumbnail_for(ui.ctx(), &item.path, item.category);
                            let tip = format!("{} ({:.1} KB)", item.name, item.size_bytes as f32 / 1024.0);
                            (item.name.clone(), tip, item.category.to_string(), tex)
                        })
                        .collect();
                    if let Some(idx) = draw_tile_grid(ui, &tiles, |i| {
                        preview.selected_path.as_deref()
                            == Some(cook_ui.scanned_items[i].path.as_path())
                    }) {
                        let path = cook_ui.scanned_items[idx].path.clone();
                        preview.select_and_decode(ui.ctx(), &path);
                        action = Some(FileBrowserAction::OpenedAsset);
                    }
                }
                FileCategory::Scripts => {
                    let tiles: Vec<(String, String, String, Option<egui::TextureHandle>)> = cook_ui
                        .scanned_scripts
                        .iter()
                        .map(|item| {
                            let tip = format!("{} ({:.1} KB)", item.name, item.size_bytes as f32 / 1024.0);
                            (item.name.clone(), tip, item.category.to_string(), None)
                        })
                        .collect();
                    if tiles.is_empty() {
                        ui.weak("No Rust files found in src/.");
                    } else if let Some(idx) = draw_tile_grid(ui, &tiles, |_| false) {
                        action = Some(FileBrowserAction::OpenScript(
                            cook_ui.scanned_scripts[idx].path.clone(),
                        ));
                    }
                }
                FileCategory::Cooker => {
                    show_asset_cooker_tools(ui, &root, project, cook_ui, logs);
                }
            });
    });

    action
}

fn draw_tile_grid(
    ui: &mut egui::Ui,
    items: &[(String, String, String, Option<egui::TextureHandle>)],
    is_selected: impl Fn(usize) -> bool,
) -> Option<usize> {
    let tile_w = 82.0;
    let tile_h = 84.0;
    let cols = ((ui.available_width() / (tile_w + 6.0)).floor() as usize).max(1);
    let mut clicked = None;

    egui::Grid::new("pyrite_files_tile_grid")
        .spacing([6.0, 6.0])
        .show(ui, |ui| {
            for (i, (name, tip, cat, thumb)) in items.iter().enumerate() {
                let selected = is_selected(i);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(tile_w, tile_h), Sense::click());
                let p = ui.painter_at(rect);
                let bg = if selected { PYRITE_CARD_HEADER } else { PYRITE_CARD_BG };
                let border = if selected {
                    Stroke::new(1.5_f32, PYRITE_ACCENT_BLUE)
                } else if resp.hovered() {
                    Stroke::new(1.0_f32, PYRITE_ACCENT_GOLD)
                } else {
                    Stroke::new(1.0_f32, PYRITE_BORDER)
                };
                p.rect_filled(rect, CornerRadius::same(4), bg);
                p.rect_stroke(rect, CornerRadius::same(4), border, egui::StrokeKind::Inside);

                let icon_rect = Rect::from_min_size(
                    Pos2::new(rect.left() + 11.0, rect.top() + 5.0),
                    Vec2::new(tile_w - 22.0, 54.0),
                );
                if let Some(tex) = thumb {
                    p.image(
                        tex.id(),
                        icon_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    let badge_col = match cat.as_str() {
                        "[SCENE]" => Color32::from_rgb(95, 165, 230),
                        "[3D]" => PYRITE_ACCENT_GOLD,
                        "[AUDIO]" => Color32::from_rgb(165, 118, 224),
                        "[RUST]" => Color32::from_rgb(232, 130, 82),
                        _ => Color32::from_rgb(112, 198, 152),
                    };
                    p.rect_filled(icon_rect, CornerRadius::same(3), PYRITE_BG_DARK);
                    p.text(
                        icon_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        cat,
                        egui::FontId::monospace(12.0),
                        badge_col,
                    );
                }

                let short = if name.chars().count() > 12 {
                    let prefix: String = name.chars().take(10).collect();
                    format!("{prefix}..")
                } else {
                    name.clone()
                };
                p.text(
                    Pos2::new(rect.center().x, rect.bottom() - 10.0),
                    egui::Align2::CENTER_CENTER,
                    short,
                    egui::FontId::proportional(10.5),
                    PYRITE_TEXT_BRIGHT,
                );
                if resp.on_hover_text(tip).clicked() {
                    clicked = Some(i);
                }

                if (i + 1) % cols == 0 {
                    ui.end_row();
                }
            }
        });

    let _ = PYRITE_TEXT_MUTED;
    clicked
}
