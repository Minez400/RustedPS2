//! Interactive Visual Node Graph (`egui-snarl 0.8`) compiling live to `#![no_std]` Rust code.

use std::collections::HashMap;

use eframe::egui::{self, Color32, Pos2, RichText};
use egui_snarl::ui::{PinInfo, SnarlPin, SnarlStyle, SnarlViewer, SnarlWidget};
use egui_snarl::{InPin, NodeId, OutPin, Snarl};
use studio_core::nodegraph::{LogicGraphSpec, LogicNode};

pub struct NodeGraphState {
    pub snarl: Snarl<LogicNode>,
    pub show_codegen_preview: bool,
    pub emit_ps2_script_api: bool,
}

impl Default for NodeGraphState {
    fn default() -> Self {
        let mut snarl = Snarl::new();
        let on_start = snarl.insert_node(Pos2::new(40.0, 40.0), LogicNode::OnStart);
        let clear = snarl.insert_node(
            Pos2::new(280.0, 40.0),
            LogicNode::SetClearColor { rgb: [10, 16, 30] },
        );
        let on_update = snarl.insert_node(Pos2::new(40.0, 180.0), LogicNode::OnFrameUpdate);
        let rot = snarl.insert_node(
            Pos2::new(280.0, 170.0),
            LogicNode::RotateEntity {
                entity_index: 0,
                speed_xyz: [0.35, 1.0, 0.15],
            },
        );
        let orbit = snarl.insert_node(
            Pos2::new(560.0, 170.0),
            LogicNode::OrbitEntity {
                entity_index: 1,
                radius: 2.55,
                speed: 1.1,
            },
        );
        snarl.connect(
            egui_snarl::OutPinId { node: on_start, output: 0 },
            egui_snarl::InPinId { node: clear, input: 0 },
        );
        snarl.connect(
            egui_snarl::OutPinId { node: on_update, output: 0 },
            egui_snarl::InPinId { node: rot, input: 0 },
        );
        snarl.connect(
            egui_snarl::OutPinId { node: rot, output: 0 },
            egui_snarl::InPinId { node: orbit, input: 0 },
        );
        Self {
            snarl,
            show_codegen_preview: true,
            emit_ps2_script_api: true,
        }
    }
}

impl NodeGraphState {
    pub fn to_graph_spec(&self) -> LogicGraphSpec {
        let mut id_map = HashMap::<NodeId, usize>::new();
        let mut nodes = Vec::new();
        for (idx, (nid, node)) in self.snarl.node_ids().enumerate() {
            id_map.insert(nid, idx);
            nodes.push((idx, node.clone()));
        }
        let mut wires = Vec::new();
        for (out_pin, in_pin) in self.snarl.wires() {
            if let (Some(&a), Some(&b)) = (id_map.get(&out_pin.node), id_map.get(&in_pin.node)) {
                wires.push((a, b));
            }
        }
        LogicGraphSpec { nodes, wires }
    }
}

struct StudioSnarlViewer;

impl SnarlViewer<LogicNode> for StudioSnarlViewer {
    fn title(&mut self, node: &LogicNode) -> String {
        node.title().to_string()
    }

    fn inputs(&mut self, node: &LogicNode) -> usize {
        usize::from(node.has_input())
    }

    fn outputs(&mut self, node: &LogicNode) -> usize {
        usize::from(node.has_output())
    }

    fn show_input(&mut self, pin: &InPin, ui: &mut egui::Ui, snarl: &mut Snarl<LogicNode>) -> impl SnarlPin + 'static {
        ui.label("Exec");
        if let Some(node) = snarl.get_node_mut(pin.id.node) {
            match node {
                LogicNode::OnButtonPressed { button } => {
                    ui.text_edit_singleline(button);
                }
                LogicNode::RotateEntity { entity_index, speed_xyz } => {
                    ui.horizontal(|ui| {
                        ui.label("Entity:");
                        ui.add(egui::DragValue::new(entity_index));
                        ui.add(egui::DragValue::new(&mut speed_xyz[1]).speed(0.05).prefix("Y:"));
                    });
                }
                LogicNode::OrbitEntity { entity_index, radius, speed } => {
                    ui.horizontal(|ui| {
                        ui.label("Entity:");
                        ui.add(egui::DragValue::new(entity_index));
                        ui.add(egui::DragValue::new(radius).speed(0.1).prefix("R:"));
                        ui.add(egui::DragValue::new(speed).speed(0.05).prefix("S:"));
                    });
                }
                LogicNode::SetClearColor { rgb } => {
                    ui.color_edit_button_srgb(rgb);
                }
                LogicNode::TriggerRumble { small_motor, large_intensity } => {
                    ui.checkbox(small_motor, "Small");
                    ui.add(egui::DragValue::new(large_intensity));
                }
                LogicNode::OnStart | LogicNode::OnFrameUpdate => {}
            }
        }
        PinInfo::circle().with_fill(Color32::from_rgb(80, 200, 255))
    }

    fn show_output(&mut self, _pin: &OutPin, ui: &mut egui::Ui, _snarl: &mut Snarl<LogicNode>) -> impl SnarlPin + 'static {
        ui.label("Next");
        PinInfo::circle().with_fill(Color32::from_rgb(100, 240, 160))
    }
}

pub fn show_nodegraph(ui: &mut egui::Ui, state: &mut NodeGraphState, export_clicked: &mut bool) {
    ui.horizontal_wrapped(|ui| {
        if ui.button("+ RotateEntity").clicked() {
            state.snarl.insert_node(
                Pos2::new(340.0, 280.0),
                LogicNode::RotateEntity {
                    entity_index: 0,
                    speed_xyz: [0.0, 1.0, 0.0],
                },
            );
        }
        if ui.button("+ OrbitEntity").clicked() {
            state.snarl.insert_node(
                Pos2::new(360.0, 320.0),
                LogicNode::OrbitEntity {
                    entity_index: 1,
                    radius: 2.5,
                    speed: 1.0,
                },
            );
        }
        if ui.button("+ OnButtonPressed").clicked() {
            state.snarl.insert_node(
                Pos2::new(320.0, 120.0),
                LogicNode::OnButtonPressed {
                    button: "CROSS".into(),
                },
            );
        }
        if ui.button("+ TriggerRumble").clicked() {
            state.snarl.insert_node(
                Pos2::new(560.0, 120.0),
                LogicNode::TriggerRumble {
                    small_motor: true,
                    large_intensity: 180,
                },
            );
        }
        ui.separator();
        ui.toggle_value(&mut state.emit_ps2_script_api, "ps2::script API");
        ui.toggle_value(&mut state.show_codegen_preview, "Show Rust Codegen");
        if ui.button("Export target/scene_logic.rs").clicked() {
            *export_clicked = true;
        }
    });
    ui.separator();

    let total_h = ui.available_height().max(160.0);
    let graph_h = if state.show_codegen_preview {
        (total_h * 0.62).max(120.0)
    } else {
        total_h
    };

    ui.allocate_ui(egui::vec2(ui.available_width(), graph_h), |ui| {
        let mut viewer = StudioSnarlViewer;
        SnarlWidget::new()
            .id(egui::Id::new("rustedps2_logic_snarl"))
            .style(SnarlStyle::new())
            .show(&mut state.snarl, &mut viewer, ui);
    });

    if state.show_codegen_preview {
        ui.separator();
        let spec = state.to_graph_spec();
        let code = if state.emit_ps2_script_api {
            spec.generate_ps2_script_module("SceneScript")
        } else {
            spec.generate_rust_module()
        };
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label(RichText::new(code).monospace().size(11.0).color(Color32::from_rgb(165, 225, 255)));
        });
    }
}
