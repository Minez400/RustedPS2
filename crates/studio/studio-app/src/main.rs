//! RustedPS2 Studio — Pyrite64-inspired desktop visual editor for PlayStation 2 Rust games & homebrew.

mod app;
mod config;
mod menu_toolbar;
mod nodegraph_panel;
mod panels;
mod viewport;
mod vram_panel;

use eframe::egui;

use crate::app::StudioApp;

fn configure_ps2_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = egui::Color32::from_rgb(16, 20, 30);
    visuals.panel_fill = egui::Color32::from_rgb(14, 18, 27);
    visuals.extreme_bg_color = egui::Color32::from_rgb(9, 12, 19);
    visuals.selection.bg_fill = egui::Color32::from_rgb(28, 96, 178);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(92, 196, 255));
    visuals.widgets.active.bg_fill = egui::Color32::from_rgb(38, 120, 212);
    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(32, 42, 62);
    visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(22, 28, 42);
    ctx.set_visuals(visuals);
}

fn main() -> eframe::Result<()> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RustedPS2 Studio — PlayStation 2 Rust Engine & Visual Editor")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "RustedPS2 Studio",
        native_options,
        Box::new(|cc| {
            configure_ps2_theme(&cc.egui_ctx);
            Ok(Box::new(StudioApp::new()))
        }),
    )
}
