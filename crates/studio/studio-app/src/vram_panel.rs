//! Interactive 4 MB GS VRAM 512-page Visual Map + Hardware Budgets + Live PCSX2 PINE IPC Monitor.

use std::time::Duration;

use eframe::egui::{self, Color32, Rect, RichText, Sense, Vec2};
use ps2_debug_bridge::pine::{EmuStatus, PineClient, PINE_DEFAULT_PORT};
use studio_core::project::StudioProject;
use studio_core::vram_model::{simulate_vram_budget, VramSegmentKind};

pub struct PineUiState {
    pub port: u16,
    pub status_text: String,
    pub emu_version: String,
    pub game_title: String,
    pub probe_addr_hex: String,
    pub last_read_value: String,
}

impl Default for PineUiState {
    fn default() -> Self {
        Self {
            port: PINE_DEFAULT_PORT,
            status_text: "Disconnected (Enable Settings -> Advanced -> PINE IPC in PCSX2)".into(),
            emu_version: "-".into(),
            game_title: "-".into(),
            probe_addr_hex: "00100000".into(),
            last_read_value: "-".into(),
        }
    }
}

fn segment_color(kind: VramSegmentKind) -> Color32 {
    match kind {
        VramSegmentKind::Framebuffer0 => Color32::from_rgb(46, 134, 222),
        VramSegmentKind::Framebuffer1 => Color32::from_rgb(84, 96, 214),
        VramSegmentKind::ZBuffer => Color32::from_rgb(235, 152, 52),
        VramSegmentKind::Texture => Color32::from_rgb(46, 204, 113),
        VramSegmentKind::Clut => Color32::from_rgb(218, 92, 218),
        VramSegmentKind::Free => Color32::from_rgb(32, 40, 56),
    }
}

pub fn show_vram_and_pine(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    pine: &mut PineUiState,
    logs: &mut Vec<String>,
) {
    let height = if project.video_mode_pal { 512 } else { 448 };
    let report = simulate_vram_budget(640, height, project.framebuffer_16bit, &project.vram_textures);

    ui.horizontal(|ui| {
        ui.heading("4 MB GS eDRAM VRAM Map (512 Pages)");
        ui.separator();
        ui.checkbox(&mut project.framebuffer_16bit, "16-bit FB+Z (PSMCT16S/PSMZ16S)");
        ui.checkbox(&mut project.video_mode_pal, "PAL (640x512)");
    });

    let used_kb = ((report.used_blocks as u32) * 256) / 1024;
    let free_kb = report.free_bytes / 1024;
    ui.label(
        RichText::new(format!(
            "Used: {used_kb} KB / 4096 KB ({} / {} blocks)  |  Free: {free_kb} KB  |  Overflows: {}",
            report.used_blocks, report.total_blocks, report.overflow_count
        ))
        .monospace()
        .color(if report.overflow_count == 0 {
            Color32::from_rgb(130, 235, 175)
        } else {
            Color32::from_rgb(255, 95, 95)
        }),
    );

    // Segmented proportional 4 MB VRAM bar
    let bar_w = ui.available_width().max(200.0);
    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 28.0), Sense::hover());
    let painter = ui.painter_at(bar_rect);
    let total_f = report.total_blocks as f32;
    let mut x = bar_rect.left();
    for seg in &report.segments {
        let w = (seg.blocks as f32 / total_f) * bar_rect.width();
        let r = Rect::from_min_size(egui::pos2(x, bar_rect.top()), Vec2::new(w.max(1.0), bar_rect.height()));
        painter.rect_filled(r, 2.0, segment_color(seg.kind));
        if w > 48.0 {
            painter.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                &seg.label,
                egui::FontId::proportional(10.5),
                Color32::WHITE,
            );
        }
        x += w;
    }

    // Legend & itemized breakdown
    ui.horizontal_wrapped(|ui| {
        for seg in &report.segments {
            let color = segment_color(seg.kind);
            ui.label(
                RichText::new(format!("■ {} ({} KB)", seg.label, seg.bytes / 1024))
                    .size(11.0)
                    .color(color),
            );
        }
    });

    ui.separator();
    ui.heading("PCSX2 PINE IPC Live Bridge (TCP 127.0.0.1:28011)");
    ui.horizontal(|ui| {
        ui.label("Port:");
        ui.add(egui::DragValue::new(&mut pine.port).range(1024..=65535));
        if ui.button("Poll PCSX2 via PINE").clicked() {
            match PineClient::connect(pine.port, Duration::from_millis(250)) {
                Ok(mut client) => {
                    let st = client.status().unwrap_or(EmuStatus::Unknown(99));
                    pine.status_text = format!("Connected ({st:?})");
                    pine.emu_version = client.version().unwrap_or_else(|_| "?".into());
                    pine.game_title = client.game_title().unwrap_or_else(|_| "?".into());
                    if let Ok(addr) = u32::from_str_radix(pine.probe_addr_hex.trim_start_matches("0x"), 16) {
                        if let Ok(word) = client.read_u32(addr) {
                            pine.last_read_value = format!("0x{word:08X}");
                        }
                    }
                    logs.push(format!(
                        "[PINE OK] {} | {} | {:?}",
                        pine.emu_version, pine.game_title, st
                    ));
                }
                Err(e) => {
                    pine.status_text = format!("Offline: {e}");
                    logs.push(format!("[PINE WARN] {e}"));
                }
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("EE Read32 Hex Addr: 0x");
        ui.text_edit_singleline(&mut pine.probe_addr_hex);
        ui.label(format!("Value: {}", pine.last_read_value));
    });
    ui.label(
        RichText::new(format!(
            "Status: {}  |  Emulator: {}  |  Title: {}",
            pine.status_text, pine.emu_version, pine.game_title
        ))
        .monospace()
        .size(11.5),
    );
}
