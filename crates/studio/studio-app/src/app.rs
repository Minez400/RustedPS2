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
use ps2_cli::scaffold::{scaffold_project, ProjectTemplate};
use studio_core::project::{SceneSnapshot, StudioProject};

use crate::config::StudioConfig;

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
    new_project_dir: String,
    new_project_tpl: ProjectTemplate,
    inspector_undo_pending: Option<SceneSnapshot>,
}

impl StudioApp {
    pub fn new() -> Self {
        let workspace_root = find_workspace_root().unwrap_or_else(|_| PathBuf::from("."));
        let project = StudioProject::demo_default(workspace_root.clone());
        let doctor_items = run_doctor();

        // Pyrite64-inspired 4-zone docking layout:
        // Left: Hierarchy | Center: Viewport | Right: Inspector | Bottom: Assets / NodeGraph / VRAM / Console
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
            new_project_dir: "target/my-ps2-game".into(),
            new_project_tpl: ProjectTemplate::Game3d,
            inspector_undo_pending: None,
        }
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

    fn show_toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("studio_toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("RUSTEDPS2 STUDIO").strong().color(Color32::from_rgb(90, 205, 255)));
                ui.separator();

                if ui.button("Undo").clicked() && self.project.undo() {
                    self.logs.push("[EDIT] Undo".into());
                }
                if ui.button("Redo").clicked() && self.project.redo() {
                    self.logs.push("[EDIT] Redo".into());
                }
                ui.separator();

                // Quick demo target selector
                egui::ComboBox::from_id_salt("target_demo_select")
                    .selected_text(&self.project.name)
                    .show_ui(ui, |ui| {
                        for demo in ["engine-demo", "cube-3d", "hello-ps2"] {
                            if ui.selectable_label(self.project.name == demo, demo).clicked() {
                                self.project.name = demo.into();
                                self.project.manifest_path = self
                                    .workspace_root
                                    .join(format!("crates/runtime/examples/{demo}/Cargo.toml"));
                            }
                        }
                    });

                let build_btn = ui.add_enabled(!self.build_busy, egui::Button::new("Build ELF"));
                if build_btn.clicked() {
                    let manifest = self.project.manifest_path.clone();
                    self.spawn_async_task("Building & verifying R5900 ELF", move || {
                        match build_and_verify(&manifest, true) {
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

                let run_btn = ui.add_enabled(
                    !self.build_busy,
                    egui::Button::new(RichText::new("▶ Build & Run PCSX2").strong().color(Color32::from_rgb(115, 245, 165))),
                );
                if run_btn.clicked() {
                    let manifest = self.project.manifest_path.clone();
                    let pcsx2 = (!self.pcsx2_path_input.trim().is_empty())
                        .then(|| PathBuf::from(self.pcsx2_path_input.trim()));
                    self.spawn_async_task("Building ELF & launching PCSX2", move || {
                        match run_in_emulator(&manifest, pcsx2.as_deref(), true) {
                            Ok(()) => "[RUN OK] Launched in PCSX2".into(),
                            Err(e) => format!("[RUN ERR] {e}"),
                        }
                    });
                }

                let iso_btn = ui.add_enabled(!self.build_busy, egui::Button::new("Export ISO"));
                if iso_btn.clicked() {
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

                if ui.button("Export .ps2scene").clicked() {
                    let out_path = self.workspace_root.join(format!("target/{}.ps2scene", self.project.name));
                    let bytes = self.project.export_ps2scene_bytes();
                    match fs::write(&out_path, &bytes) {
                        Ok(()) => self.logs.push(format!(
                            "[OK] Exported {} ({} bytes, {} entities)",
                            out_path.display(),
                            bytes.len(),
                            self.project.scene.entities.len()
                        )),
                        Err(e) => self.logs.push(format!("[ERR] Failed to write .ps2scene: {e}")),
                    }
                }

                ui.separator();
                ui.label("PCSX2:");
                let pcsx2_edit = ui.add(
                    egui::TextEdit::singleline(&mut self.pcsx2_path_input)
                        .hint_text("auto-detect or path to pcsx2-qt.exe")
                        .desired_width(170.0),
                );
                if pcsx2_edit.lost_focus() {
                    let trimmed = self.pcsx2_path_input.trim().to_string();
                    self.studio_cfg.pcsx2_path = (!trimmed.is_empty()).then_some(trimmed);
                    let _ = self.studio_cfg.save();
                }
                if ui.button("Browse PCSX2...").clicked() {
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
                            Err(e) => self.logs.push(format!("[WARN] PCSX2 set, failed saving config: {e}")),
                        }
                    }
                }
            });

            // Second compact row: Quick New Project Scaffolder
            ui.horizontal(|ui| {
                ui.weak("New Project:");
                ui.add(egui::TextEdit::singleline(&mut self.new_project_dir).desired_width(170.0));
                egui::ComboBox::from_id_salt("new_proj_tpl")
                    .selected_text(self.new_project_tpl.as_str())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.new_project_tpl, ProjectTemplate::Game3d, "game-3d");
                        ui.selectable_value(&mut self.new_project_tpl, ProjectTemplate::Game2d, "game-2d");
                        ui.selectable_value(&mut self.new_project_tpl, ProjectTemplate::HomebrewApp, "homebrew-app");
                    });
                if ui.button("Scaffold Project").clicked() {
                    let dir = self.workspace_root.join(&self.new_project_dir);
                    match scaffold_project(&dir, self.new_project_tpl, Some(&self.workspace_root)) {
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
            });
        });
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

        // Keyboard shortcuts: Ctrl+Z / Ctrl+Y
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z)) {
            let _ = self.project.undo();
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Y)) {
            let _ = self.project.redo();
        }

        self.show_toolbar(ctx);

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
