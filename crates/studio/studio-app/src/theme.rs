//! Pyrite64-inspired dark charcoal-slate theme, egui_dock styling, and collapsible component card helper.

use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};
use egui_dock::Style as DockStyle;

pub const PYRITE_BG_DARK: Color32 = Color32::from_rgb(20, 22, 27);
pub const PYRITE_PANEL_BG: Color32 = Color32::from_rgb(27, 29, 36);
pub const PYRITE_CARD_BG: Color32 = Color32::from_rgb(35, 38, 47);
pub const PYRITE_CARD_HEADER: Color32 = Color32::from_rgb(44, 48, 59);
pub const PYRITE_BORDER: Color32 = Color32::from_rgb(58, 63, 76);
pub const PYRITE_ACCENT_BLUE: Color32 = Color32::from_rgb(76, 134, 214);
pub const PYRITE_ACCENT_GOLD: Color32 = Color32::from_rgb(212, 162, 74);
pub const PYRITE_TEXT_BRIGHT: Color32 = Color32::from_rgb(232, 236, 242);
pub const PYRITE_TEXT_MUTED: Color32 = Color32::from_rgb(148, 156, 172);

/// Applies the Pyrite64 charcoal-slate visual palette globally to `egui::Context`.
pub fn configure_pyrite_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = PYRITE_PANEL_BG;
    visuals.panel_fill = PYRITE_PANEL_BG;
    visuals.faint_bg_color = Color32::from_rgb(31, 34, 42);
    visuals.extreme_bg_color = PYRITE_BG_DARK;
    visuals.selection.bg_fill = PYRITE_ACCENT_BLUE;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(130, 185, 255));

    visuals.widgets.noninteractive.bg_fill = PYRITE_CARD_BG;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, PYRITE_BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, PYRITE_TEXT_BRIGHT);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(3);

    visuals.widgets.inactive.bg_fill = PYRITE_CARD_HEADER;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, PYRITE_BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, PYRITE_TEXT_BRIGHT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(3);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(56, 62, 76);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, PYRITE_ACCENT_BLUE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(3);

    visuals.widgets.active.bg_fill = PYRITE_ACCENT_BLUE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(3);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    ctx.set_style(style);
}

/// Configures `egui_dock::Style` with crisp charcoal tabs matching Pyrite64.
pub fn pyrite_dock_style(ctx: &egui::Context) -> DockStyle {
    let mut dock = DockStyle::from_egui(ctx.style().as_ref());
    dock.tab_bar.bg_fill = PYRITE_BG_DARK;
    dock.tab_bar.hline_color = PYRITE_BORDER;
    dock.tab_bar.height = 24.0;

    dock.tab.tab_body.bg_fill = PYRITE_PANEL_BG;
    dock.tab.tab_body.stroke = Stroke::new(1.0_f32, PYRITE_BORDER);
    dock.tab.tab_body.inner_margin = Margin::same(6);

    dock.tab.inactive.bg_fill = PYRITE_BG_DARK;
    dock.tab.inactive.text_color = PYRITE_TEXT_MUTED;
    dock.tab.hovered.bg_fill = PYRITE_CARD_BG;
    dock.tab.hovered.text_color = PYRITE_TEXT_BRIGHT;
    dock.tab.active.bg_fill = PYRITE_CARD_HEADER;
    dock.tab.active.text_color = Color32::WHITE;
    dock.tab.focused.bg_fill = PYRITE_CARD_HEADER;
    dock.tab.focused.text_color = Color32::WHITE;
    dock.tab.focused.outline_color = PYRITE_ACCENT_BLUE;
    dock.tab.active.outline_color = PYRITE_BORDER;

    dock.separator.color_idle = PYRITE_BG_DARK;
    dock.separator.color_hovered = PYRITE_ACCENT_BLUE;
    dock.separator.color_dragged = PYRITE_ACCENT_GOLD;
    dock.separator.width = 3.0;
    dock
}

/// Renders a Pyrite64-style collapsible inspector card (`▼ Title` dark bar + framed body).
pub fn show_pyrite_card(
    ui: &mut egui::Ui,
    id_salt: &str,
    title: &str,
    default_open: bool,
    add_body: impl FnOnce(&mut egui::Ui),
) {
    let id = ui.make_persistent_id(id_salt);
    let mut open = ui.data_mut(|d| d.get_temp::<bool>(id).unwrap_or(default_open));

    egui::Frame::NONE
        .fill(PYRITE_CARD_BG)
        .stroke(Stroke::new(1.0_f32, PYRITE_BORDER))
        .corner_radius(CornerRadius::same(4))
        .show(ui, |ui| {
            let header_res = egui::Frame::NONE
                .fill(PYRITE_CARD_HEADER)
                .inner_margin(Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let arrow = if open { "v" } else { ">" };
                        ui.label(
                            RichText::new(format!("{arrow}  {title}"))
                                .strong()
                                .size(12.0)
                                .color(PYRITE_TEXT_BRIGHT),
                        );
                    });
                })
                .response
                .interact(egui::Sense::click());

            if header_res.clicked() {
                open = !open;
                ui.data_mut(|d| d.insert_temp(id, open));
            }

            if open {
                egui::Frame::NONE
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, add_body);
            }
        });
    ui.add_space(4.0);
}
