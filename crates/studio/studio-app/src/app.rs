//! Root `StudioApp` docking shell (`egui_dock 0.17`), toolbar, and async PS2 build/run worker.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use eframe::egui::{self, Color32, RichText};
use egui_dock::{DockArea, DockState, NodeIndex, Style, TabViewer};
use ps2_cli::builder::{build_and_verify, find_workspace_root};
use ps2_cli::cook_cmd::run_iso;
use ps2_cli::doctor::{find_pcsx2, run_doctor, CheckItem};
use ps2_cli::runner::run_in_emulator;
use ps2_cli::scaffold::scaffold_project;
use ps2_cooker::pipeline::{cook_project_assets, PipelineOptions};
use studio_core::project::{SceneSnapshot, StudioProject};

use crate::config::StudioConfig;
use crate::menu_toolbar::{
    show_menu_and_toolbar, show_new_project_modal, NewProjectModalState, StudioCommand,
};

use crate::nodegraph_panel::{show_nodegraph, NodeGraphState};
use crate::panels::{
    show_asset_browser, show_console, show_hierarchy, show_inspector, AssetCookerUiState,
};
use crate::viewport::{show_viewport, ViewportState};
use crate::vram_panel::{show_vram_and_pine, PineUiState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioTab {
    Hierarchy,
    Viewport,
    Inspector,
    AssetBrowser,
    NodeGraph,
    VramAndPine,
    Console,
}

pub struct StudioApp {
    workspace_root: PathBuf,
    project: StudioProject,
    dock_state: DockState<StudioTab>,
    viewport: ViewportState,
    selected_entity: Option<usize>,
    selected_light: Option<usize>,
    cook_ui: AssetCookerUiState,
    nodegraph: NodeGraphState,
    pine: PineUiState,
    doctor_items: Vec<CheckItem>,
    logs: Vec<String>,
    build_rx: Option<Receiver<String>>,
    build_busy: bool,
    studio_cfg: StudioConfig,
    pcsx2_path_input: String,
    new_proj_modal: NewProjectModalState,
    inspector_undo_pending: Option<SceneSnapshot>,
}

impl StudioApp {
    pub fn new() -> Self {
        let workspace_root = find_workspace_root().unwrap_or_else(|_| PathBuf::from("."));
        let project = StudioProject::demo_default(workspace_root.clone());
        let doctor_items = run_doctor();

        let dock_state = Self::build_pyrite_dock();

        let studio_cfg = StudioConfig::load();
        let pcsx2_path_input = studio_cfg
            .pcsx2_path
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty() && Path::new(p).is_file())
            .map(String::from)
            .or_else(|| find_pcsx2(None).map(|p| p.display().to_string()))
            .unwrap_or_default();

        let logs = vec![
            format!("RustedPS2 Studio initialized (workspace: {})", workspace_root.display()),
            if pcsx2_path_input.is_empty() {
                "PCSX2 not found automatically: click 'Browse PCSX2...' or set PCSX2_PATH.".into()
            } else {
                format!("PCSX2 detected: {pcsx2_path_input}")
            },
            "Ready: edit scene, export .ps2scene / Rust Node Graph, or click Build & Run PCSX2.".into(),
        ];

        let new_proj_modal = NewProjectModalState::with_default_parent(&workspace_root);

        Self {
            workspace_root,
            project,
            dock_state,
            viewport: ViewportState::default(),
            selected_entity: Some(0),
            selected_light: None,
            cook_ui: AssetCookerUiState::default(),
            nodegraph: NodeGraphState::default(),
            pine: PineUiState::default(),
            doctor_items,
            logs,
            build_rx: None,
            build_busy: false,
            studio_cfg,
            pcsx2_path_input,
            new_proj_modal,
            inspector_undo_pending: None,
        }
    }

    fn build_pyrite_dock() -> DockState<StudioTab> {
        let mut dock_state = DockState::new(vec![StudioTab::Viewport]);
        let surface = dock_state.main_surface_mut();
        let [center, _bottom] = surface.split_below(
            NodeIndex::root(),
            0.66,
            vec![
                StudioTab::VramAndPine,
                StudioTab::NodeGraph,
                StudioTab::AssetBrowser,
                StudioTab::Console,
            ],
        );
        let [center, _right] = surface.split_right(center, 0.76, vec![StudioTab::Inspector]);
        let [_left, _center] = surface.split_left(center, 0.22, vec![StudioTab::Hierarchy]);
        dock_state
    }

    fn spawn_async_task(&mut self, label: &str, job: impl FnOnce() -> String + Send + 'static) {
        if self.build_busy {
            self.logs.push("[WARN] A build/run task is already running...".into());
            return;
        }
        self.logs.push(format!("[TASK] {label}..."));
        self.build_busy = true;
        let (tx, rx) = mpsc::channel();
        self.build_rx = Some(rx);
        thread::spawn(move || {
            let msg = job();
            let _ = tx.send(msg);
        });
    }

    fn poll_async_task(&mut self, ctx: &egui::Context) {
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

    fn handle_command(&mut self, ctx: &egui::Context, cmd: StudioCommand) {
        match cmd {
            StudioCommand::OpenNewProjectModal => {
                self.new_proj_modal.open = true;
                self.new_proj_modal.error_msg = None;
            }
            StudioCommand::OpenProjectFolder => {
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
                        self.logs.push(format!("[OK] Opened project: {}", manifest.display()));
                    } else {
                        self.logs.push(format!("[ERR] No Cargo.toml found in {}", dir.display()));
                    }
                }
            }
            StudioCommand::SaveScene => {
                let out_path = self.workspace_root.join(format!("target/{}.ps2scene", self.project.name));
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
            StudioCommand::SaveNodeGraph => {
                let code = self.nodegraph.to_graph_spec().generate_rust_module();
                let out_path = self.workspace_root.join("target/scene_logic.rs");
                match fs::write(&out_path, code) {
                    Ok(()) => self.logs.push(format!("[OK] Exported Node Graph -> {}", out_path.display())),
                    Err(e) => self.logs.push(format!("[ERR] Failed exporting Node Graph: {e}")),
                }
            }
            StudioCommand::CookAssets => {
                let root = self
                    .project
                    .manifest_path
                    .parent()
                    .unwrap_or(&self.workspace_root)
                    .to_path_buf();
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
            StudioCommand::BuildElf { release } => {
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
            StudioCommand::RunPcsx2 => {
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
            StudioCommand::ExportIso => {
                let manifest = self.project.manifest_path.clone();
                let iso_out = self.workspace_root.join(format!("target/{}.iso", self.project.name));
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
            StudioCommand::ConfigurePcsx2 => {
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
                self.logs.push("[OK] Layout reset to Pyrite64 default.".into());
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
            }
            StudioCommand::Quit => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

struct StudioTabViewer<'a> {
    workspace_root: &'a PathBuf,
    project: &'a mut StudioProject,
    viewport: &'a mut ViewportState,
    selected_entity: &'a mut Option<usize>,
    selected_light: &'a mut Option<usize>,
    cook_ui: &'a mut AssetCookerUiState,
    nodegraph: &'a mut NodeGraphState,
    pine: &'a mut PineUiState,
    doctor_items: &'a [CheckItem],
    logs: &'a mut Vec<String>,
    refresh_doctor: &'a mut bool,
    export_nodegraph: &'a mut bool,
    inspector_undo_pending: &'a mut Option<SceneSnapshot>,
}

impl TabViewer for StudioTabViewer<'_> {
    type Tab = StudioTab;

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        match tab {
            StudioTab::Hierarchy => "Hierarchy".into(),
            StudioTab::Viewport => "3D Viewport (PS2 Fidelity)".into(),
            StudioTab::Inspector => "Inspector".into(),
            StudioTab::AssetBrowser => "Asset Cooker".into(),
            StudioTab::NodeGraph => "Node Graph (Rust Codegen)".into(),
            StudioTab::VramAndPine => "4MB VRAM Map & PINE IPC".into(),
            StudioTab::Console => "Console & Doctor".into(),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        let _ = self.workspace_root;
        match tab {
            StudioTab::Hierarchy => {
                show_hierarchy(ui, self.project, self.selected_entity, self.selected_light);
            }
            StudioTab::Viewport => {
                show_viewport(ui, self.viewport, self.project, self.selected_entity);
            }
            StudioTab::Inspector => {
                show_inspector(
                    ui,
                    self.project,
                    *self.selected_entity,
                    *self.selected_light,
                    self.inspector_undo_pending,
                );
            }
            StudioTab::AssetBrowser => {
                show_asset_browser(ui, self.project, self.cook_ui, self.logs);
            }
            StudioTab::NodeGraph => {
                show_nodegraph(ui, self.nodegraph, self.export_nodegraph);
            }
            StudioTab::VramAndPine => {
                show_vram_and_pine(ui, self.project, self.pine, self.logs);
            }
            StudioTab::Console => {
                show_console(ui, self.doctor_items, self.logs, self.refresh_doctor);
            }
        }
    }
}

impl eframe::App for StudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_async_task(ctx);

        // Keyboard shortcuts: Ctrl+Z / Ctrl+Y / Ctrl+S
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z)) {
            let _ = self.project.undo();
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Y)) {
            let _ = self.project.redo();
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::S)) {
            self.handle_command(ctx, StudioCommand::SaveScene);
        }

        if let Some(cmd) = show_menu_and_toolbar(
            ctx,
            &self.project,
            &mut self.new_proj_modal,
            self.build_busy,
            &self.pcsx2_path_input,
        ) {
            self.handle_command(ctx, cmd);
        }

        if let Some((dir, tpl)) = show_new_project_modal(ctx, &mut self.new_proj_modal) {
            match scaffold_project(&dir, tpl, Some(&self.workspace_root)) {
                Ok(manifest) => {
                    self.logs.push(format!("[OK] Created project: {}", manifest.display()));
                    self.project.manifest_path = manifest;
                    self.project.name = dir
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("ps2-game")
                        .to_string();
                }
                Err(e) => self.logs.push(format!("[ERR] Scaffold failed: {e}")),
            }
        }

        let mut refresh_doctor = false;
        let mut export_nodegraph = false;

        egui::TopBottomPanel::bottom("studio_status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let status = self
                    .logs
                    .last()
                    .map(String::as_str)
                    .unwrap_or("Ready");
                let color = if status.contains("ERR") {
                    Color32::from_rgb(255, 115, 115)
                } else if status.contains("PASS") || status.contains("OK") {
                    Color32::from_rgb(115, 240, 165)
                } else {
                    Color32::from_rgb(175, 200, 235)
                };
                if self.build_busy {
                    ui.spinner();
                }
                ui.label(RichText::new(status).monospace().size(11.5).color(color));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(format!(
                        "Ctrl+Z Undo | Ctrl+Y Redo | Drag Gizmo X/Y/Z | Entities: {}",
                        self.project.scene.entities.len()
                    ));
                });
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let mut viewer = StudioTabViewer {
                workspace_root: &self.workspace_root,
                project: &mut self.project,
                viewport: &mut self.viewport,
                selected_entity: &mut self.selected_entity,
                selected_light: &mut self.selected_light,
                cook_ui: &mut self.cook_ui,
                nodegraph: &mut self.nodegraph,
                pine: &mut self.pine,
                doctor_items: &self.doctor_items,
                logs: &mut self.logs,
                refresh_doctor: &mut refresh_doctor,
                export_nodegraph: &mut export_nodegraph,
                inspector_undo_pending: &mut self.inspector_undo_pending,
            };
            DockArea::new(&mut self.dock_state)
                .style(Style::from_egui(ctx.style().as_ref()))
                .show_inside(ui, &mut viewer);
        });

        if refresh_doctor {
            self.doctor_items = run_doctor();
            self.logs.push("[DOCTOR] Toolchain checks refreshed.".into());
        }
        if export_nodegraph {
            let code = self.nodegraph.to_graph_spec().generate_rust_module();
            let out_path = self.workspace_root.join("target/scene_logic.rs");
            match fs::write(&out_path, code) {
                Ok(()) => self
                    .logs
                    .push(format!("[OK] Exported Rust Node Graph -> {}", out_path.display())),
                Err(e) => self.logs.push(format!("[ERR] Failed exporting Node Graph: {e}")),
            }
        }
    }
}
