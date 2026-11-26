//! Studio command dispatcher & async build/cook/run task helpers for `StudioApp`.

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use eframe::egui;
use ps2_cli::builder::build_and_verify;
use ps2_cli::cook_cmd::run_iso;
use ps2_cli::doctor::run_doctor;
use ps2_cli::runner::run_in_emulator;
use ps2_cooker::pipeline::{cook_project_assets, PipelineOptions};

use crate::app::StudioApp;
use crate::menu_toolbar::StudioCommand;

impl StudioApp {
    pub(crate) fn spawn_async_task(
        &mut self,
        label: &str,
        job: impl FnOnce() -> String + Send + 'static,
    ) {
        if self.build_busy {
            self.logs.push("[WARN] A build/run task is already running...".into());
            return;
        }
        self.logs.push(format!("[TASK] {label}..."));
        self.build_busy = true;
        let (tx, rx) = mpsc::channel();
        self.build_rx = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(job());
        });
    }

    pub(crate) fn poll_async_task(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.build_rx {
            if let Ok(msg) = rx.try_recv() {
                self.logs.push(msg);
                self.build_busy = false;
                self.build_rx = None;
            } else {
                ctx.request_repaint();
            }
        }
    }

    pub(crate) fn project_root(&self) -> PathBuf {
        self.project
            .manifest_path
            .parent()
            .unwrap_or(&self.workspace_root)
            .to_path_buf()
    }

    pub(crate) fn handle_command(&mut self, ctx: &egui::Context, cmd: StudioCommand) {
        match cmd {
            StudioCommand::OpenNewProjectModal => {
                self.new_proj_modal.open = true;
                self.new_proj_modal.error_msg = None;
            }
            StudioCommand::OpenProjectFolder => self.open_project_folder(),
            StudioCommand::SaveScene => self.save_active_scene(),
            StudioCommand::SaveNodeGraph => self.save_nodegraph_code(),
            StudioCommand::CookAssets => self.run_cook_assets_task(),
            StudioCommand::BuildElf { release } => self.run_build_elf_task(release),
            StudioCommand::RunPcsx2 => self.run_pcsx2_task(),
            StudioCommand::ExportIso => self.run_export_iso_task(),
            StudioCommand::ConfigurePcsx2 => self.configure_pcsx2_picker(),
            StudioCommand::ClearPcsx2 => {
                self.pcsx2_path_input.clear();
                self.studio_cfg.pcsx2_path = None;
                let _ = self.studio_cfg.save();
                self.logs.push("[INFO] Cleared saved PCSX2 path.".into());
            }
            StudioCommand::Undo => {
                if self.project.undo() {
                    self.logs.push("[EDIT] Undo".into());
                }
            }
            StudioCommand::Redo => {
                if self.project.redo() {
                    self.logs.push("[EDIT] Redo".into());
                }
            }
            StudioCommand::AddCube => {
                let idx = self.project.add_cube_entity();
                self.selected_entity = Some(idx);
                self.selected_light = None;
                self.asset_preview.clear();
            }
            StudioCommand::DeleteSelected => {
                if let Some(idx) = self.selected_entity {
                    if self.project.remove_entity(idx) {
                        self.selected_entity = None;
                    }
                }
            }
            StudioCommand::ResetLayout => {
                self.dock_state = Self::build_pyrite_dock();
                self.logs.push("[OK] Layout reset to Pyrite64 5-Zone default.".into());
            }
            StudioCommand::RunDoctor => {
                self.doctor_items = run_doctor();
                self.logs.push("[DOCTOR] Toolchain checks refreshed.".into());
            }
            StudioCommand::SelectDemo(demo) => {
                self.project.name = demo.clone();
                self.project.manifest_path = self
                    .workspace_root
                    .join(format!("crates/runtime/examples/{demo}/Cargo.toml"));
                self.cook_ui.rescan(&self.project_root());
            }
            StudioCommand::Quit => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn open_project_folder(&mut self) {
        if let Some(dir) = rfd::FileDialog::new()
            .set_title("Open RustedPS2 Project Folder")
            .pick_folder()
        {
            let manifest = dir.join("Cargo.toml");
            if manifest.is_file() {
                self.project.name = dir
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("ps2-game")
                    .to_string();
                self.project.manifest_path = manifest.clone();
                self.studio_cfg.last_project_dir = Some(dir.display().to_string());
                let _ = self.studio_cfg.save();
                self.cook_ui.rescan(&dir);
                self.logs.push(format!("[OK] Opened project: {}", manifest.display()));
            } else {
                self.logs.push(format!("[ERR] No Cargo.toml found in {}", dir.display()));
            }
        }
    }

    fn save_active_scene(&mut self) {
        let target_dir = self.project_root().join("target");
        let _ = fs::create_dir_all(&target_dir);
        let out_path = target_dir.join(format!("{}.ps2scene", self.project.name));
        let bytes = self.project.export_ps2scene_bytes();
        match fs::write(&out_path, &bytes) {
            Ok(()) => self.logs.push(format!(
                "[OK] Saved {} ({} bytes, {} entities)",
                out_path.display(),
                bytes.len(),
                self.project.scene.entities.len()
            )),
            Err(e) => self.logs.push(format!("[ERR] Failed to write .ps2scene: {e}")),
        }
    }

    fn save_nodegraph_code(&mut self) {
        let target_dir = self.project_root().join("target");
        let _ = fs::create_dir_all(&target_dir);
        let spec = self.nodegraph.to_graph_spec();
        let code = if self.nodegraph.emit_ps2_script_api {
            spec.generate_ps2_script_module("SceneScript")
        } else {
            spec.generate_rust_module()
        };
        let out_path = target_dir.join("scene_logic.rs");
        match fs::write(&out_path, code) {
            Ok(()) => self.logs.push(format!("[OK] Exported Node Graph -> {}", out_path.display())),
            Err(e) => self.logs.push(format!("[ERR] Failed exporting Node Graph: {e}")),
        }
    }

    fn run_cook_assets_task(&mut self) {
        let root = self.project_root();
        self.spawn_async_task("Cooking assets -> target/cooked/data.rpak", move || {
            match cook_project_assets(&root, PipelineOptions::default()) {
                Ok(rep) => format!(
                    "[COOK OK] {} total ({} cooked, {} cached) -> {}",
                    rep.total_assets,
                    rep.cooked_count,
                    rep.reused_count,
                    rep.rpak_path.display()
                ),
                Err(e) => format!("[COOK ERR] {e}"),
            }
        });
    }

    fn run_build_elf_task(&mut self, release: bool) {
        let manifest = self.project.manifest_path.clone();
        self.spawn_async_task("Cooking assets & building R5900 ELF", move || {
            match build_and_verify(&manifest, release) {
                Ok(art) => format!(
                    "[PASS] {} ({} insns, {} f32 ops, {} legalized)",
                    art.elf_path.display(),
                    art.report.instructions_scanned,
                    art.report.single_float_insns,
                    art.legalized.total()
                ),
                Err(e) => format!("[BUILD ERR] {e}"),
            }
        });
    }

    fn run_pcsx2_task(&mut self) {
        let manifest = self.project.manifest_path.clone();
        let pcsx2 = (!self.pcsx2_path_input.trim().is_empty())
            .then(|| PathBuf::from(self.pcsx2_path_input.trim()));
        self.spawn_async_task("Cooking assets, building ELF & launching PCSX2", move || {
            match run_in_emulator(&manifest, pcsx2.as_deref(), true) {
                Ok(()) => "[RUN OK] Launched in PCSX2".into(),
                Err(e) => format!("[RUN ERR] {e}"),
            }
        });
    }

    fn run_export_iso_task(&mut self) {
        let manifest = self.project.manifest_path.clone();
        let iso_out = self.project_root().join(format!("target/{}.iso", self.project.name));
        let vmode = if self.project.video_mode_pal { "pal" } else { "ntsc" }.to_string();
        self.spawn_async_task("Building ELF & bootable PS2 ISO9660", move || {
            match build_and_verify(&manifest, true)
                .and_then(|art| run_iso(&art.elf_path, &iso_out, &vmode, &[]))
            {
                Ok(msg) => format!("[ISO OK] {msg}"),
                Err(e) => format!("[ISO ERR] {e}"),
            }
        });
    }

    fn configure_pcsx2_picker(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title("Select PCSX2 Executable");
        #[cfg(windows)]
        {
            dialog = dialog.add_filter("Executable", &["exe"]);
        }
        if let Some(picked) = dialog.pick_file() {
            let picked_str = picked.display().to_string();
            self.pcsx2_path_input = picked_str.clone();
            self.studio_cfg.pcsx2_path = Some(picked_str.clone());
            match self.studio_cfg.save() {
                Ok(()) => self.logs.push(format!("[OK] PCSX2 saved: {picked_str}")),
                Err(e) => self.logs.push(format!("[WARN] PCSX2 set, save failed: {e}")),
            }
        }
    }
}
