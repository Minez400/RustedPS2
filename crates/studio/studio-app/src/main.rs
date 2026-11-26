//! RustedPS2 Studio — Pyrite64-inspired desktop visual editor for PlayStation 2 Rust games & homebrew.

mod app;
mod commands;
mod config;
mod menu_toolbar;
mod nodegraph_panel;
mod panels;
mod theme;
mod viewport;

use eframe::egui;

use crate::app::StudioApp;
use crate::theme::configure_pyrite_theme;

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
            configure_pyrite_theme(&cc.egui_ctx);
            Ok(Box::new(StudioApp::new()))
        }),
    )
}
