//! Pyrite64-inspired minimal MenuBar (`Project | Edit | Build | View`) + right quick-build strip
//! and centered `New Project...` modal.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, RichText};
use ps2_cli::scaffold::ProjectTemplate;
use studio_core::project::StudioProject;

use crate::theme::{PYRITE_ACCENT_GOLD, PYRITE_BG_DARK};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StudioCommand {
    ReturnToLauncher,
    OpenNewProjectModal,
    OpenProjectFolder,
    SaveScene,
    SaveNodeGraph,
    CookAssets,
    BuildElf { release: bool },
    RunPcsx2,
    ExportIso,
    ConfigurePcsx2,
    ClearPcsx2,
    Undo,
    Redo,
    AddCube,
    DeleteSelected,
    ResetLayout,
    RunDoctor,
    SelectDemo(String),
    Quit,
}

#[derive(Clone, Debug)]
pub struct NewProjectModalState {
    pub open: bool,
    pub project_name: String,
    pub parent_dir: String,
    pub template: ProjectTemplate,
    pub error_msg: Option<String>,
}

impl NewProjectModalState {
    pub fn with_default_parent(workspace_root: &Path) -> Self {
        Self {
            open: false,
            project_name: "my_ps2_game".into(),
            parent_dir: workspace_root.join("target").display().to_string(),
            template: ProjectTemplate::Game3d,
            error_msg: None,
        }
    }
}

/// Validates New Project modal inputs and returns the resolved directory path.
pub fn validate_new_project_inputs(name: &str, parent_dir: &str) -> Result<PathBuf, String> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err("Project name cannot be empty.".into());
    }
    if clean_name.contains('/') || clean_name.contains('\\') || clean_name.contains("..") {
        return Err("Project name must be a valid single folder name.".into());
    }
    let clean_parent = parent_dir.trim();
    if clean_parent.is_empty() {
        return Err("Parent directory cannot be empty.".into());
    }
    Ok(Path::new(clean_parent).join(clean_name))
}

pub fn show_menu_and_toolbar(
    ctx: &egui::Context,
    project: &StudioProject,
    _modal: &mut NewProjectModalState,
    build_busy: bool,
    pcsx2_path: &str,
) -> Option<StudioCommand> {
    let mut cmd: Option<StudioCommand> = None;

    egui::TopBottomPanel::top("pyrite_menu_bar")
        .frame(egui::Frame::NONE.fill(PYRITE_BG_DARK).inner_margin(egui::Margin::symmetric(8, 4)))
        .show(ctx, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("Project", |ui| {
                    if ui.button("Welcome Hub / Switch Project...").clicked() {
                        cmd = Some(StudioCommand::ReturnToLauncher);
                        ui.close();
                    }
                    if ui.button("New Project...").clicked() {
                        cmd = Some(StudioCommand::OpenNewProjectModal);
                        ui.close();
                    }
                    if ui.button("Open Project...").clicked() {
                        cmd = Some(StudioCommand::OpenProjectFolder);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Save All (rps2.toml, Scenes, Code)   Ctrl+S").clicked() {
                        cmd = Some(StudioCommand::SaveScene);
                        ui.close();
                    }
                    if ui.button("Export Node Graph -> src/scene_logic.rs").clicked() {
                        cmd = Some(StudioCommand::SaveNodeGraph);
                        ui.close();
                    }
                    ui.separator();
                    ui.menu_button("Open Example", |ui| {
                        for demo in [
                            "engine-demo",
                            "cube-3d",
                            "text-and-hud",
                            "layers-2d-3d",
                            "assets-and-save",
                            "hello-ps2",
                        ] {
                            if ui.selectable_label(project.name == demo, demo).clicked() {
                                cmd = Some(StudioCommand::SelectDemo(demo.into()));
                                ui.close();
                            }
                        }
                    });
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        cmd = Some(StudioCommand::Quit);
                        ui.close();
                    }
                });

                ui.menu_button("Edit", |ui| {
                    if ui.button("Undo   Ctrl+Z").clicked() {
                        cmd = Some(StudioCommand::Undo);
                        ui.close();
                    }
                    if ui.button("Redo   Ctrl+Y").clicked() {
                        cmd = Some(StudioCommand::Redo);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("+ Add Cube Entity").clicked() {
                        cmd = Some(StudioCommand::AddCube);
                        ui.close();
                    }
                    if ui.button("Delete Selected   Del").clicked() {
                        cmd = Some(StudioCommand::DeleteSelected);
                        ui.close();
                    }
                });

                ui.menu_button("Build", |ui| {
                    if ui.add_enabled(!build_busy, egui::Button::new("Cook Project Assets (.rpak)")).clicked() {
                        cmd = Some(StudioCommand::CookAssets);
                        ui.close();
                    }
                    if ui.add_enabled(!build_busy, egui::Button::new("Build ELF (Release)")).clicked() {
                        cmd = Some(StudioCommand::BuildElf { release: true });
                        ui.close();
                    }
                    if ui.add_enabled(!build_busy, egui::Button::new("Build ELF (Debug)")).clicked() {
                        cmd = Some(StudioCommand::BuildElf { release: false });
                        ui.close();
                    }
                    if ui.add_enabled(!build_busy, egui::Button::new("▶ Build & Run in PCSX2")).clicked() {
                        cmd = Some(StudioCommand::RunPcsx2);
                        ui.close();
                    }
                    if ui.add_enabled(!build_busy, egui::Button::new("Export Bootable ISO9660")).clicked() {
                        cmd = Some(StudioCommand::ExportIso);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Configure PCSX2 Executable...").clicked() {
                        cmd = Some(StudioCommand::ConfigurePcsx2);
                        ui.close();
                    }
                    if ui.button("Clear Saved PCSX2 Path").clicked() {
                        cmd = Some(StudioCommand::ClearPcsx2);
                        ui.close();
                    }
                    if ui.button("Run Toolchain Doctor").clicked() {
                        cmd = Some(StudioCommand::RunDoctor);
                        ui.close();
                    }
                });

                ui.menu_button("View", |ui| {
                    if ui.button("Reset Layout (Pyrite64 Default)").clicked() {
                        cmd = Some(StudioCommand::ResetLayout);
                        ui.close();
                    }
                });

                ui.separator();
                ui.label(
                    RichText::new(&project.name)
                        .strong()
                        .color(PYRITE_ACCENT_GOLD),
                );

                // Clean slim action buttons on the right
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Hub").on_hover_text("Return to Welcome Hub").clicked() {
                        cmd = Some(StudioCommand::ReturnToLauncher);
                    }
                    let pcsx2_label = if pcsx2_path.trim().is_empty() {
                        RichText::new("Set PCSX2").color(Color32::from_rgb(255, 185, 95))
                    } else {
                        let exe_name = Path::new(pcsx2_path)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("pcsx2-qt.exe");
                        RichText::new(exe_name).color(Color32::from_rgb(130, 230, 175))
                    };
                    if ui.button(pcsx2_label).on_hover_text("Configure PCSX2 Path").clicked() {
                        cmd = Some(StudioCommand::ConfigurePcsx2);
                    }
                    if ui.add_enabled(!build_busy, egui::Button::new("ISO")).clicked() {
                        cmd = Some(StudioCommand::ExportIso);
                    }
                    if ui
                        .add_enabled(
                            !build_busy,
                            egui::Button::new(
                                RichText::new("▶ Run")
                                    .strong()
                                    .color(Color32::from_rgb(115, 245, 165)),
                            ),
                        )
                        .clicked()
                    {
                        cmd = Some(StudioCommand::RunPcsx2);
                    }
                    if ui.add_enabled(!build_busy, egui::Button::new("Build")).clicked() {
                        cmd = Some(StudioCommand::BuildElf { release: true });
                    }
                    if ui.button("Save").clicked() {
                        cmd = Some(StudioCommand::SaveScene);
                    }
                });
            });
        });

    cmd
}

pub fn show_new_project_modal(
    ctx: &egui::Context,
    modal: &mut NewProjectModalState,
) -> Option<(PathBuf, ProjectTemplate)> {
    if !modal.open {
        return None;
    }

    let mut create_target: Option<(PathBuf, ProjectTemplate)> = None;
    let mut keep_open = modal.open;

    egui::Window::new("Create RustedPS2 Project")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(430.0);
            ui.horizontal(|ui| {
                ui.label("Project Name:");
                ui.text_edit_singleline(&mut modal.project_name);
            });
            ui.horizontal(|ui| {
                ui.label("Parent Folder:");
                ui.add(egui::TextEdit::singleline(&mut modal.parent_dir).desired_width(230.0));
                if ui.button("Browse...").clicked() {
                    if let Some(folder) = rfd::FileDialog::new()
                        .set_title("Choose Parent Directory")
                        .pick_folder()
                    {
                        modal.parent_dir = folder.display().to_string();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Template:");
                egui::ComboBox::from_id_salt("modal_proj_tpl")
                    .selected_text(modal.template.as_str())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut modal.template, ProjectTemplate::Game3d, "game-3d (3D Orbit & HUD)");
                        ui.selectable_value(&mut modal.template, ProjectTemplate::Game2d, "game-2d (Sprites, Fonts & .rpak)");
                        ui.selectable_value(&mut modal.template, ProjectTemplate::HomebrewApp, "homebrew-app (RAM/VRAM Monitor)");
                    });
            });

            if let Some(err) = &modal.error_msg {
                ui.label(RichText::new(err).color(Color32::from_rgb(255, 115, 115)));
            }

            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Create & Open").clicked() {
                    match validate_new_project_inputs(&modal.project_name, &modal.parent_dir) {
                        Ok(dir) => {
                            modal.error_msg = None;
                            create_target = Some((dir, modal.template));
                        }
                        Err(e) => {
                            modal.error_msg = Some(e);
                        }
                    }
                }
                if ui.button("Cancel").clicked() {
                    modal.open = false;
                    modal.error_msg = None;
                }
            });
        });

    if !keep_open {
        modal.open = false;
    }
    if create_target.is_some() {
        modal.open = false;
    }
    create_target
}

#[cfg(test)]
mod tests {
    use super::validate_new_project_inputs;

    #[test]
    fn new_project_modal_validation_rejects_empty_or_traversal_names() {
        assert!(validate_new_project_inputs("", "F:/Games").is_err());
        assert!(validate_new_project_inputs("../evil", "F:/Games").is_err());
        assert!(validate_new_project_inputs("bad/name", "F:/Games").is_err());
        assert!(validate_new_project_inputs("my_game", "").is_err());

        let ok = validate_new_project_inputs("my_game", "F:/Games").expect("valid target");
        assert!(ok.ends_with("my_game"));
    }
}
