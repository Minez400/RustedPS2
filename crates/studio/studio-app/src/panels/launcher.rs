//! Pyrite64-inspired Welcome Hub (`Create Project`, `Open Project`, `Toolchain` + Recent Projects).

use std::path::PathBuf;

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use ps2_cli::doctor::CheckItem;

use crate::theme::{
    PYRITE_ACCENT_BLUE, PYRITE_ACCENT_GOLD, PYRITE_BG_DARK, PYRITE_BORDER, PYRITE_CARD_BG,
    PYRITE_CARD_HEADER, PYRITE_PANEL_BG, PYRITE_TEXT_BRIGHT, PYRITE_TEXT_MUTED,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LauncherAction {
    CreateProject,
    OpenProject,
    OpenRecent(PathBuf),
    OpenExample(String),
    RefreshToolchain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolchainSummary {
    pub ready_count: usize,
    pub total_count: usize,
    pub all_ok: bool,
}

pub fn evaluate_toolchain_status(items: &[CheckItem]) -> ToolchainSummary {
    let total_count = items.len();
    let ready_count = items.iter().filter(|i| i.ok).count();
    ToolchainSummary {
        ready_count,
        total_count,
        all_ok: total_count > 0 && ready_count == total_count,
    }
}

#[derive(Default)]
pub struct LauncherState {
    pub show_toolchain_details: bool,
}

pub fn show_launcher_hub(
    ctx: &egui::Context,
    state: &mut LauncherState,
    recent_projects: &[String],
    doctor_items: &[CheckItem],
    pcsx2_path: &str,
) -> Option<LauncherAction> {
    let mut action: Option<LauncherAction> = None;

    egui::TopBottomPanel::bottom("launcher_footer")
        .frame(egui::Frame::NONE.fill(PYRITE_BG_DARK).inner_margin(egui::Margin::symmetric(14, 8)))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("v0.1.0").size(11.5).color(PYRITE_TEXT_MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new("RustedPS2 Studio — Pure #![no_std] PlayStation 2 Rust Engine")
                            .size(11.5)
                            .color(PYRITE_TEXT_MUTED),
                    );
                });
            });
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(PYRITE_BG_DARK))
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let avail = ui.available_width();
                ui.add_space(28.0);

                // Brand banner matching Pyrite64 logo area
                ui.vertical_centered(|ui| {
                    let (logo_rect, _) =
                        ui.allocate_exact_size(Vec2::new(340.0, 74.0), Sense::hover());
                    draw_rustedps2_emblem(ui.painter(), logo_rect);
                });

                ui.add_space(16.0);
                draw_checkered_band(ui, avail);

                // Middle surface with 3 large Pyrite64 cartridge cards
                egui::Frame::NONE
                    .fill(PYRITE_PANEL_BG)
                    .inner_margin(egui::Margin::symmetric(24, 28))
                    .show(ui, |ui| {
                        ui.set_width(avail);
                        ui.vertical_centered(|ui| {
                            let tc = evaluate_toolchain_status(doctor_items);
                            ui.allocate_ui_with_layout(
                                Vec2::new(660.0_f32.min(avail - 32.0), 160.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 24.0;
                                    if cartridge_card(
                                        ui,
                                        Color32::from_rgb(138, 144, 156),
                                        Color32::from_rgb(106, 112, 124),
                                        "+",
                                        "Create Project",
                                        "New #![no_std] PS2 crate",
                                    ) {
                                        action = Some(LauncherAction::CreateProject);
                                    }

                                    if cartridge_card(
                                        ui,
                                        PYRITE_ACCENT_GOLD,
                                        Color32::from_rgb(174, 128, 48),
                                        "DIR",
                                        "Open Project",
                                        "Select folder with Cargo.toml",
                                    ) {
                                        action = Some(LauncherAction::OpenProject);
                                    }

                                    let tc_fill = if tc.all_ok {
                                        Color32::from_rgb(66, 148, 86)
                                    } else {
                                        Color32::from_rgb(154, 112, 52)
                                    };
                                    let pcsx2_note = if pcsx2_path.trim().is_empty() {
                                        format!("{}/{} checks (set PCSX2)", tc.ready_count, tc.total_count)
                                    } else {
                                        format!("{}/{} Ready + PCSX2", tc.ready_count, tc.total_count)
                                    };
                                    if cartridge_card(
                                        ui,
                                        Color32::from_rgb(132, 138, 148),
                                        tc_fill,
                                        "SDK",
                                        "Toolchain",
                                        &pcsx2_note,
                                    ) {
                                        state.show_toolchain_details = !state.show_toolchain_details;
                                        action = Some(LauncherAction::RefreshToolchain);
                                    }
                                },
                            );
                        });

                        if state.show_toolchain_details {
                            ui.add_space(14.0);
                            ui.vertical_centered(|ui| {
                                egui::Frame::NONE
                                    .fill(PYRITE_CARD_BG)
                                    .stroke(Stroke::new(1.0_f32, PYRITE_BORDER))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(egui::Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.set_max_width(640.0);
                                        for item in doctor_items {
                                            ui.horizontal(|ui| {
                                                let col = if item.ok {
                                                    Color32::from_rgb(110, 230, 155)
                                                } else {
                                                    Color32::from_rgb(255, 190, 95)
                                                };
                                                ui.label(
                                                    RichText::new(if item.ok { "[OK]" } else { "[WARN]" })
                                                        .strong()
                                                        .color(col),
                                                );
                                                ui.label(RichText::new(item.name).strong());
                                                ui.weak(&item.detail);
                                            });
                                        }
                                    });
                            });
                        }
                    });

                draw_checkered_band(ui, avail);
                ui.add_space(18.0);

                // Recent projects & built-in SDK examples
                ui.vertical_centered(|ui| {
                    ui.set_max_width(680.0);
                    if !recent_projects.is_empty() {
                        ui.label(
                            RichText::new("Recent Projects")
                                .strong()
                                .size(13.0)
                                .color(PYRITE_ACCENT_GOLD),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for raw in recent_projects {
                                let p = PathBuf::from(raw);
                                let title = p
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or(raw.as_str());
                                if ui
                                    .button(RichText::new(title).color(PYRITE_TEXT_BRIGHT))
                                    .on_hover_text(raw)
                                    .clicked()
                                {
                                    action = Some(LauncherAction::OpenRecent(p));
                                }
                            }
                        });
                        ui.add_space(14.0);
                    }

                    ui.label(
                        RichText::new("Built-in PS2 Examples")
                            .strong()
                            .size(13.0)
                            .color(PYRITE_ACCENT_BLUE),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for ex in [
                            "engine-demo",
                            "cube-3d",
                            "text-and-hud",
                            "layers-2d-3d",
                            "assets-and-save",
                            "hello-ps2",
                        ] {
                            if ui.button(ex).clicked() {
                                action = Some(LauncherAction::OpenExample(ex.into()));
                            }
                        }
                    });
                });
            });
        });

    action
}

fn draw_rustedps2_emblem(painter: &egui::Painter, rect: Rect) {
    let cx = rect.left() + 64.0;
    let cy = rect.center().y;
    let r = 24.0;
    let hex = |dx: f32, dy: f32| Pos2::new(cx + dx, cy + dy);
    let top = [hex(0.0, -r), hex(r * 0.86, -r * 0.5), hex(0.0, 0.0), hex(-r * 0.86, -r * 0.5)];
    let left = [hex(-r * 0.86, -r * 0.5), hex(0.0, 0.0), hex(0.0, r), hex(-r * 0.86, r * 0.5)];
    let right = [hex(0.0, 0.0), hex(r * 0.86, -r * 0.5), hex(r * 0.86, r * 0.5), hex(0.0, r)];

    painter.add(egui::Shape::convex_polygon(top.to_vec(), Color32::from_rgb(245, 205, 86), Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(left.to_vec(), Color32::from_rgb(212, 162, 62), Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(right.to_vec(), Color32::from_rgb(154, 108, 34), Stroke::NONE));
    painter.circle_filled(hex(r * 0.72, -r * 0.82), 9.0, PYRITE_ACCENT_BLUE);

    painter.text(
        Pos2::new(cx + 42.0, cy),
        egui::Align2::LEFT_CENTER,
        "RustedPS2",
        egui::FontId::proportional(34.0),
        PYRITE_TEXT_BRIGHT,
    );
    painter.text(
        Pos2::new(cx + 212.0, cy - 12.0),
        egui::Align2::LEFT_CENTER,
        "Studio",
        egui::FontId::proportional(14.0),
        PYRITE_TEXT_MUTED,
    );
}

fn draw_checkered_band(ui: &mut egui::Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 10.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, Color32::from_rgb(16, 18, 22));
    let step = 6.0;
    let cols = (rect.width() / step) as i32;
    for row in 0..2 {
        for col in 0..cols {
            if (row + col) % 2 == 0 {
                let x = rect.left() + col as f32 * step;
                let y = rect.top() + row as f32 * 5.0;
                p.rect_filled(
                    Rect::from_min_size(Pos2::new(x, y), Vec2::new(3.0, 3.0)),
                    0.0,
                    Color32::from_rgb(38, 42, 50),
                );
            }
        }
    }
}

fn cartridge_card(
    ui: &mut egui::Ui,
    shell_color: Color32,
    inner_color: Color32,
    badge: &str,
    title: &str,
    subtitle: &str,
) -> bool {
    let mut clicked = false;
    ui.vertical(|ui| {
        ui.set_width(196.0);
        let (card_rect, resp) = ui.allocate_exact_size(Vec2::new(196.0, 106.0), Sense::click());
        clicked = resp.clicked();
        let p = ui.painter_at(card_rect);
        let stroke = if resp.hovered() {
            Stroke::new(2.0_f32, PYRITE_ACCENT_BLUE)
        } else {
            Stroke::new(1.0_f32, PYRITE_BORDER)
        };
        p.rect_filled(card_rect, CornerRadius::same(10), shell_color);
        p.rect_stroke(card_rect, CornerRadius::same(10), stroke, egui::StrokeKind::Inside);

        let label_rect = card_rect.shrink2(Vec2::new(28.0, 16.0));
        p.rect_filled(label_rect, CornerRadius::same(5), inner_color);
        p.text(
            label_rect.center(),
            egui::Align2::CENTER_CENTER,
            badge,
            egui::FontId::monospace(24.0),
            PYRITE_TEXT_BRIGHT,
        );

        ui.add_space(6.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(title).strong().size(13.5).color(PYRITE_TEXT_BRIGHT));
            ui.label(RichText::new(subtitle).size(11.0).color(PYRITE_TEXT_MUTED));
        });
    });
    let _ = (PYRITE_CARD_HEADER,);
    clicked
}
