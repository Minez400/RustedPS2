//! Root `StudioApp` Pyrite64 5-Zone Modular Docking Shell (`egui_dock 0.17`).

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use eframe::egui::{self, Color32, RichText};
use egui_dock::{DockArea, DockState, NodeIndex, Style, TabViewer};
use ps2_cli::builder::find_workspace_root;
use ps2_cli::doctor::{find_pcsx2, run_doctor, CheckItem};
use ps2_cli::scaffold::scaffold_project;
use studio_core::project::{SceneSnapshot, StudioProject};
use studio_core::project_io::open_project_from_dir;

use crate::config::StudioConfig;
use crate::menu_toolbar::{
    show_menu_and_toolbar, show_new_project_modal, NewProjectModalState, StudioCommand,
};
use crate::nodegraph_panel::{show_nodegraph, NodeGraphState};
use crate::panels::assets::{show_assets_browser, AssetBrowserState, AssetPreviewCache};
use crate::panels::code_editor::{show_code_editor, CodeEditorState};
use crate::panels::inspector::show_inspector;
use crate::panels::log_console::show_log_console;
use crate::panels::memory_iso::{show_memory_and_iso, PineUiState};
use crate::panels::project_settings::show_project_settings;
use crate::panels::scene_graph::show_scene_graph;
use crate::panels::scenes::{show_scenes_panel, ScenesPanelState};
use crate::viewport::{show_viewport, ViewportState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioTab {
    Scenes,
    SceneGraph,
    Viewport,
    CodeEditor,
    Inspector,
    ProjectSettings,
    Assets,
    MemoryAndIso,
    NodeGraph,
    LogConsole,
}

pub struct StudioApp {
    pub(crate) workspace_root: PathBuf,
    pub(crate) project: StudioProject,
    pub(crate) dock_state: DockState<StudioTab>,
    pub(crate) viewport: ViewportState,
    pub(crate) scenes_ui: ScenesPanelState,
    pub(crate) selected_entity: Option<usize>,
    pub(crate) selected_light: Option<usize>,
    pub(crate) cook_ui: AssetBrowserState,
    pub(crate) code_editor: CodeEditorState,
    pub(crate) asset_preview: AssetPreviewCache,
    pub(crate) nodegraph: NodeGraphState,
    pub(crate) pine: PineUiState,
    pub(crate) doctor_items: Vec<CheckItem>,
    pub(crate) logs: Vec<String>,
    pub(crate) build_rx: Option<Receiver<String>>,
    pub(crate) build_busy: bool,
    pub(crate) studio_cfg: StudioConfig,
    pub(crate) pcsx2_path_input: String,
    pub(crate) new_proj_modal: NewProjectModalState,
    pub(crate) inspector_undo_pending: Option<SceneSnapshot>,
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
            format!("RustedPS2 Studio v2 initialized (workspace: {})", workspace_root.display()),
            if pcsx2_path_input.is_empty() {
                "PCSX2 not found automatically: click 'Browse PCSX2...' or set PCSX2_PATH.".into()
            } else {
                format!("PCSX2 detected: {pcsx2_path_input}")
            },
            "Ready: [W] Move | [E] Rotate | [R] Scale | Click assets for visual preview | ▶ Run.".into(),
        ];

        let mut app = Self {
            new_proj_modal: NewProjectModalState::with_default_parent(&workspace_root),
            workspace_root,
            project,
            dock_state,
            viewport: ViewportState::default(),
            scenes_ui: ScenesPanelState::default(),
            selected_entity: Some(0),
            selected_light: None,
            cook_ui: AssetBrowserState::default(),
            code_editor: CodeEditorState::default(),
            asset_preview: AssetPreviewCache::default(),
            nodegraph: NodeGraphState::default(),
            pine: PineUiState::default(),
            doctor_items,
            logs,
            build_rx: None,
            build_busy: false,
            studio_cfg,
            pcsx2_path_input,
            inspector_undo_pending: None,
        };
        let initial_root = app.project_root();
        app.cook_ui.rescan(&initial_root);
        app.code_editor.scan_project(&initial_root);
        app
    }

    /// Loads any real PS2 Cargo workspace from `dir`, resetting viewport, caches, and code editor cleanly.
    pub fn open_project_dir(&mut self, dir: &Path) -> Result<(), String> {
        let loaded = open_project_from_dir(dir)?;
        self.project = loaded;
        self.selected_entity = (!self.project.scene.entities.is_empty()).then_some(0);
        self.selected_light = None;
        self.inspector_undo_pending = None;
        self.viewport = ViewportState::default();
        self.asset_preview.clear();
        self.pine.cached_disk_sizes = None;
        self.cook_ui.rescan(dir);
        self.code_editor.scan_project(dir);
        self.studio_cfg.push_recent_project(dir);
        let _ = self.studio_cfg.save();
        self.logs.push(format!(
            "[OK] Opened project '{}' ({} entities, {} scene(s))",
            self.project.name,
            self.project.scene.entities.len(),
            self.project.scenes.len()
        ));
        Ok(())
    }

    /// Pyrite64 Modular Dock Layout:
    /// Left-Top: Scenes | Left-Bottom: SceneGraph | Center: Viewport/Code/NodeGraph | Right: Inspector/Settings | Bottom: Assets/Memory/Log
    pub(crate) fn build_pyrite_dock() -> DockState<StudioTab> {
        let mut dock_state = DockState::new(vec![
            StudioTab::Viewport,
            StudioTab::CodeEditor,
            StudioTab::NodeGraph,
        ]);
        let surface = dock_state.main_surface_mut();
        let [center, _bottom] = surface.split_below(
            NodeIndex::root(),
            0.67,
            vec![
                StudioTab::Assets,
                StudioTab::MemoryAndIso,
                StudioTab::LogConsole,
            ],
        );
        let [center, _right] = surface.split_right(
            center,
            0.76,
            vec![StudioTab::Inspector, StudioTab::ProjectSettings],
        );
        let [left_top, _center] = surface.split_left(center, 0.21, vec![StudioTab::Scenes]);
        let [_, _left_bottom] = surface.split_below(left_top, 0.30, vec![StudioTab::SceneGraph]);
        dock_state
    }
}

struct StudioTabViewer<'a> {
    project_root: &'a Path,
    project: &'a mut StudioProject,
    viewport: &'a mut ViewportState,
    scenes_ui: &'a mut ScenesPanelState,
    selected_entity: &'a mut Option<usize>,
    selected_light: &'a mut Option<usize>,
    cook_ui: &'a mut AssetBrowserState,
    code_editor: &'a mut CodeEditorState,
    asset_preview: &'a mut AssetPreviewCache,
    nodegraph: &'a mut NodeGraphState,
    pine: &'a mut PineUiState,
    doctor_items: &'a [CheckItem],
    logs: &'a mut Vec<String>,
    refresh_doctor: &'a mut bool,
    export_nodegraph: &'a mut bool,
    clear_asset_preview: &'a mut bool,
    inspector_undo_pending: &'a mut Option<SceneSnapshot>,
}

impl TabViewer for StudioTabViewer<'_> {
    type Tab = StudioTab;

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        match tab {
            StudioTab::Scenes => "Scenes".into(),
            StudioTab::SceneGraph => "SceneGraph".into(),
            StudioTab::Viewport => "3D Viewport (PS2 Fidelity)".into(),
            StudioTab::CodeEditor => "Rust Code (src/)".into(),
            StudioTab::Inspector => "Inspector".into(),
            StudioTab::ProjectSettings => "Project Settings".into(),
            StudioTab::Assets => "Assets".into(),
            StudioTab::MemoryAndIso => "Memory & ISO".into(),
            StudioTab::NodeGraph => "Node Graph (Rust)".into(),
            StudioTab::LogConsole => "Log & Doctor".into(),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab {
            StudioTab::Scenes => show_scenes_panel(
                ui,
                self.project,
                self.scenes_ui,
                self.selected_entity,
                self.selected_light,
            ),
            StudioTab::SceneGraph => show_scene_graph(
                ui,
                self.project,
                self.selected_entity,
                self.selected_light,
                self.clear_asset_preview,
            ),
            StudioTab::Viewport => show_viewport(
                ui,
                self.viewport,
                self.project,
                self.selected_entity,
                self.clear_asset_preview,
            ),
            StudioTab::CodeEditor => show_code_editor(
                ui,
                self.project_root,
                self.code_editor,
                self.logs,
            ),
            StudioTab::Inspector => show_inspector(
                ui,
                self.project,
                *self.selected_entity,
                *self.selected_light,
                self.asset_preview,
                self.inspector_undo_pending,
            ),
            StudioTab::ProjectSettings => show_project_settings(ui, self.project, self.logs),
            StudioTab::Assets => {
                show_assets_browser(ui, self.project, self.cook_ui, self.asset_preview, self.logs);
            }
            StudioTab::MemoryAndIso => show_memory_and_iso(ui, self.project, self.pine, self.logs),
            StudioTab::NodeGraph => show_nodegraph(ui, self.nodegraph, self.export_nodegraph),
            StudioTab::LogConsole => show_log_console(ui, self.doctor_items, self.logs, self.refresh_doctor),
        }
    }
}

impl eframe::App for StudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_async_task(ctx);

        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z)) {
            let _ = self.project.undo();
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Y)) {
            let _ = self.project.redo();
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::S)) {
            self.handle_command(ctx, StudioCommand::SaveScene);
        }
        if !ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
            self.handle_command(ctx, StudioCommand::DeleteSelected);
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
                    if let Err(err) = self.open_project_dir(&dir) {
                        self.logs.push(format!("[ERR] Created, but open failed: {err}"));
                    } else {
                        self.logs.push(format!("[OK] Created project: {}", manifest.display()));
                    }
                }
                Err(e) => self.logs.push(format!("[ERR] Scaffold failed: {e}")),
            }
        }

        let mut refresh_doctor = false;
        let mut export_nodegraph = false;
        let mut clear_asset_preview = false;

        egui::TopBottomPanel::bottom("studio_status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let status = self.logs.last().map(String::as_str).unwrap_or("Ready");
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
                        "[W] Move [E] Rot [R] Scale | Ctrl+S Save | Scene: {} | Entities: {}",
                        self.project.active_scene_name(),
                        self.project.scene.entities.len()
                    ));
                });
            });
        });

        let active_root = self.project_root();
        egui::CentralPanel::default().show(ctx, |ui| {
            let mut viewer = StudioTabViewer {
                project_root: &active_root,
                project: &mut self.project,
                viewport: &mut self.viewport,
                scenes_ui: &mut self.scenes_ui,
                selected_entity: &mut self.selected_entity,
                selected_light: &mut self.selected_light,
                cook_ui: &mut self.cook_ui,
                code_editor: &mut self.code_editor,
                asset_preview: &mut self.asset_preview,
                nodegraph: &mut self.nodegraph,
                pine: &mut self.pine,
                doctor_items: &self.doctor_items,
                logs: &mut self.logs,
                refresh_doctor: &mut refresh_doctor,
                export_nodegraph: &mut export_nodegraph,
                clear_asset_preview: &mut clear_asset_preview,
                inspector_undo_pending: &mut self.inspector_undo_pending,
            };
            DockArea::new(&mut self.dock_state)
                .style(Style::from_egui(ctx.style().as_ref()))
                .show_inside(ui, &mut viewer);
        });

        if clear_asset_preview {
            self.asset_preview.clear();
        }
        if refresh_doctor {
            self.doctor_items = run_doctor();
            self.logs.push("[DOCTOR] Toolchain checks refreshed.".into());
        }
        if export_nodegraph {
            self.handle_command(ctx, StudioCommand::SaveNodeGraph);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::StudioApp;

    #[test]
    fn studio_app_initializes_pyrite_dock_and_pcsx2_discovery_cleanly() {
        let app = StudioApp::new();
        assert_eq!(app.project.active_scene_name(), "Scene_Main");
        assert_eq!(app.project.scene.entities.len(), 3);
        assert!(!app.logs.is_empty());
    }
}
