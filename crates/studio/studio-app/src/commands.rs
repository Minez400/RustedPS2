//! Studio command dispatcher & async build/cook/run task helpers for `StudioApp`.

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use eframe::egui;
use ps2_cli::builder::build_and_verify;
use ps2_cli::cook_cmd::run_iso;
use ps2_cli::doctor::run_doctor;
use ps2_cli::runner::spawn_in_emulator;
use ps2_cooker::pipeline::{cook_project_assets, PipelineOptions};
use studio_core::project::StudioProject;
use studio_core::project_io::save_project_to_disk;

use crate::app::StudioApp;
use crate::menu_toolbar::StudioCommand;
use crate::viewport::ViewportState;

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
                } else if let Some(l_idx) = self.selected_light {
                    if self.project.remove_light(l_idx) {
                        self.selected_light = None;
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
                let dir = self
                    .workspace_root
                    .join(format!("crates/runtime/examples/{demo}"));
                match self.open_project_dir(&dir) {
                    Ok(()) => {
                        if demo == "engine-demo" && self.project.scene.entities.is_empty() {
                            self.project = StudioProject::demo_default(self.workspace_root.clone());
                            self.selected_entity = Some(0);
                            self.selected_light = None;
                            self.viewport = ViewportState::default();
                        }
                    }
                    Err(e) => self.logs.push(format!("[ERR] Cannot open example '{demo}': {e}")),
                }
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
            if let Err(e) = self.open_project_dir(&dir) {
                self.logs.push(format!("[ERR] {e}"));
            }
        }
    }

    fn save_active_scene(&mut self) {
        if self.code_editor.dirty {
            match self.code_editor.save_active_file() {
                Ok(p) => self.logs.push(format!("[CODE] Saved {}", p.display())),
                Err(e) => self.logs.push(format!("[ERR] Code save failed: {e}")),
            }
        }
        match save_project_to_disk(&mut self.project) {
            Ok(files) => self.logs.push(format!(
                "[OK] Saved {} file(s) ({} entities in active scene)",
                files.len(),
                self.project.scene.entities.len()
            )),
            Err(e) => self.logs.push(format!("[ERR] Failed saving project: {e}")),
        }
    }

    fn save_nodegraph_code(&mut self) {
        let root = self.project_root();
        let src_dir = root.join("src");
        let _ = fs::create_dir_all(&src_dir);
        let spec = self.nodegraph.to_graph_spec();
        let code = if self.nodegraph.emit_ps2_script_api {
            spec.generate_ps2_script_module("SceneScript")
        } else {
            spec.generate_rust_module()
        };
        let out_path = src_dir.join("scene_logic.rs");
        match fs::write(&out_path, code) {
            Ok(()) => {
                self.code_editor.scan_project(&root);
                self.logs.push(format!("[OK] Exported Node Graph -> {}", out_path.display()));
            }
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
            match spawn_in_emulator(&manifest, pcsx2.as_deref(), true) {
                Ok(pid) => format!("[RUN OK] Launched PCSX2 (PID {pid})"),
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
