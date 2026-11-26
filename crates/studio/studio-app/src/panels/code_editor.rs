//! Built-in Rust Code (`src/`, `Cargo.toml`, `rps2.toml`, `+ New Script`) Editor tab for Studio.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use eframe::egui::{self, Color32, RichText};

#[derive(Clone, Debug)]
pub struct ProjectCodeFile {
    pub label: String,
    pub path: PathBuf,
}

#[derive(Default)]
pub struct CodeEditorState {
    pub scanned_root: Option<PathBuf>,
    pub files: Vec<ProjectCodeFile>,
    pub active_path: Option<PathBuf>,
    pub buffer: String,
    pub dirty: bool,
    pub new_script_name: String,
}

impl CodeEditorState {
    pub fn scan_project(&mut self, project_root: &Path) {
        self.scanned_root = Some(project_root.to_path_buf());
        self.files.clear();

        let src_dir = project_root.join("src");
        collect_rs_files(&src_dir, "src", &mut self.files);
        for root_file in ["Cargo.toml", "rps2.toml", "build.rs"] {
            let p = project_root.join(root_file);
            if p.is_file() {
                self.files.push(ProjectCodeFile {
                    label: root_file.to_string(),
                    path: p,
                });
            }
        }

        let active_missing = self
            .active_path
            .as_ref()
            .is_none_or(|cur| !self.files.iter().any(|f| &f.path == cur));
        if active_missing {
            if let Some(first) = self.files.first() {
                let first_path = first.path.clone();
                let _ = self.open_file(&first_path);
            } else {
                self.active_path = None;
                self.buffer.clear();
                self.dirty = false;
            }
        }
    }

    pub fn open_file(&mut self, path: &Path) -> Result<(), String> {
        let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
        self.active_path = Some(path.to_path_buf());
        self.buffer = text;
        self.dirty = false;
        Ok(())
    }

    pub fn save_active_file(&mut self) -> Result<PathBuf, String> {
        let Some(path) = self.active_path.clone() else {
            return Err("No code file open".into());
        };
        fs::write(&path, &self.buffer).map_err(|e| e.to_string())?;
        self.dirty = false;
        Ok(path)
    }

    pub fn create_new_script(&mut self, project_root: &Path, raw_name: &str) -> Result<PathBuf, String> {
        let stem = sanitize_script_stem(raw_name);
        let scripts_dir = project_root.join("src/scripts");
        fs::create_dir_all(&scripts_dir).map_err(|e| e.to_string())?;
        let path = scripts_dir.join(format!("{stem}.rs"));
        if path.exists() {
            return Err(format!("Script '{}' already exists", path.display()));
        }
        let body = format!(
            "//! RustedPS2 gameplay script: `{stem}.rs`\nuse ps2::prelude::*;\n\npub fn on_update(entity: EntityId, dt: f32) {{\n    rotate(entity, 0.0, 1.2 * dt, 0.0);\n    if pad(0).down(Btn::Cross) {{\n        move_by(entity, 0.0, 1.5 * dt, 0.0);\n    }}\n}}\n"
        );
        fs::write(&path, body).map_err(|e| e.to_string())?;
        self.scan_project(project_root);
        let _ = self.open_file(&path);
        Ok(path)
    }
}

pub fn show_code_editor(
    ui: &mut egui::Ui,
    project_root: &Path,
    state: &mut CodeEditorState,
    logs: &mut Vec<String>,
) {
    if state.scanned_root.as_deref() != Some(project_root) {
        state.scan_project(project_root);
    }

    ui.horizontal_wrapped(|ui| {
        let title = state
            .active_path
            .as_ref()
            .and_then(|p| p.strip_prefix(project_root).ok())
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "No file selected".into());
        let dirty_mark = if state.dirty { " *" } else { "" };
        ui.label(
            RichText::new(format!("{title}{dirty_mark}"))
                .strong()
                .monospace()
                .color(Color32::from_rgb(120, 215, 255)),
        );
        ui.separator();

        if ui.add_enabled(state.active_path.is_some(), egui::Button::new("Save File")).clicked() {
            match state.save_active_file() {
                Ok(p) => logs.push(format!("[CODE] Saved {}", p.display())),
                Err(e) => logs.push(format!("[ERR] Save code failed: {e}")),
            }
        }
        if ui.button("Reload").clicked() {
            let cur = state.active_path.clone();
            state.scan_project(project_root);
            if let Some(p) = cur {
                let _ = state.open_file(&p);
            }
        }
        ui.separator();
        ui.add(
            egui::TextEdit::singleline(&mut state.new_script_name)
                .hint_text("player_ctrl")
                .desired_width(110.0),
        );
        if ui.button("+ New Script (.rs)").clicked() {
            let name = state.new_script_name.clone();
            match state.create_new_script(project_root, &name) {
                Ok(p) => {
                    state.new_script_name.clear();
                    logs.push(format!("[CODE] Created {}", p.display()));
                }
                Err(e) => logs.push(format!("[ERR] {e}")),
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Open in VS Code").clicked() {
                open_in_vscode(project_root, logs);
            }
        });
    });
    ui.separator();

    ui.columns(2, |cols| {
        let avail_h = cols[0].available_height().max(220.0);
        egui::ScrollArea::vertical()
            .id_salt("code_file_tree")
            .max_height(avail_h)
            .show(&mut cols[0], |ui| {
                ui.set_min_width(150.0);
                let files = state.files.clone();
                for f in files {
                    let selected = state.active_path.as_ref() == Some(&f.path);
                    if ui.selectable_label(selected, &f.label).clicked() {
                        if let Err(e) = state.open_file(&f.path) {
                            logs.push(format!("[ERR] Failed opening {}: {e}", f.path.display()));
                        }
                    }
                }
            });

        egui::ScrollArea::both()
            .id_salt("code_editor_scroll")
            .max_height(avail_h)
            .show(&mut cols[1], |ui| {
                let resp = ui.add(
                    egui::TextEdit::multiline(&mut state.buffer)
                        .code_editor()
                        .font(egui::FontId::monospace(12.5))
                        .desired_width(f32::INFINITY)
                        .desired_rows(26),
                );
                if resp.changed() {
                    state.dirty = true;
                }
            });
    });
}

fn collect_rs_files(dir: &Path, prefix: &str, out: &mut Vec<ProjectCodeFile>) {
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
            collect_rs_files(&path, &format!("{prefix}/{name}"), out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(ProjectCodeFile {
                label: format!("{prefix}/{name}"),
                path,
            });
        }
    }
}

fn sanitize_script_stem(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .trim_end_matches(".rs")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "new_script".into()
    } else {
        clean
    }
}

fn open_in_vscode(project_root: &Path, logs: &mut Vec<String>) {
    #[cfg(windows)]
    let res = Command::new("cmd")
        .args(["/C", "code"])
        .arg(project_root)
        .spawn();
    #[cfg(not(windows))]
    let res = Command::new("code").arg(project_root).spawn();

    match res {
        Ok(_) => logs.push(format!("[OK] Opened VS Code at {}", project_root.display())),
        Err(e) => logs.push(format!("[WARN] Could not launch `code`: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::CodeEditorState;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn code_editor_scans_saves_and_creates_new_rust_scripts() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("rustedps2_code_ed_{nanos}"));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();

        let mut ed = CodeEditorState::default();
        ed.scan_project(&root);
        assert!(ed.files.iter().any(|f| f.label == "src/main.rs"));
        assert!(ed.files.iter().any(|f| f.label == "Cargo.toml"));
        assert_eq!(ed.buffer, "fn main() {}\n");

        let created = ed.create_new_script(&root, "HeroSpin").expect("create script");
        assert!(created.ends_with("herospin.rs"));
        assert!(created.is_file());
        assert!(ed.buffer.contains("pub fn on_update"));

        ed.buffer.push_str("// edited\n");
        ed.dirty = true;
        ed.save_active_file().expect("save script");
        assert!(!ed.dirty);
        assert!(fs::read_to_string(&created).unwrap().contains("// edited"));

        let _ = fs::remove_dir_all(&root);
    }
}
