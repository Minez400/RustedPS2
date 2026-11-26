//! Memory & ISO Inspector (32 MB EE RAM, 4 MB GS VRAM, 2 MB SPU2, .rpak/ISO sectors + PINE IPC).

use std::time::Duration;

use eframe::egui::{self, Color32, Rect, RichText, Sense, Vec2};
use ps2_debug_bridge::pine::{EmuStatus, PineClient, PINE_DEFAULT_PORT};
use studio_core::memory_budget::{compute_hardware_summary, scan_project_build_sizes};
use studio_core::project::StudioProject;
use studio_core::settings::EeRamProfile;
use studio_core::vram_model::VramSegmentKind;

pub struct PineUiState {
    pub port: u16,
    pub status_text: String,
    pub emu_version: String,
    pub game_title: String,
    pub probe_addr_hex: String,
    pub last_read_value: String,
    pub cached_disk_sizes: Option<(String, usize, usize, usize)>,
}

impl Default for PineUiState {
    fn default() -> Self {
        Self {
            port: PINE_DEFAULT_PORT,
            status_text: "Disconnected (Settings -> Advanced -> PINE IPC in PCSX2)".into(),
            emu_version: "-".into(),
            game_title: "-".into(),
            probe_addr_hex: "00100000".into(),
            last_read_value: "-".into(),
            cached_disk_sizes: None,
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

fn draw_budget_bar(ui: &mut egui::Ui, label: &str, used: usize, total: usize, fill: Color32) {
    let frac = ((used as f32) / (total.max(1) as f32)).clamp(0.0, 1.0);
    let free_kb = total.saturating_sub(used) / 1024;
    let total_kb = total / 1024;
    let used_kb = used / 1024;

    ui.horizontal(|ui| {
        ui.label(RichText::new(label).strong().size(11.5));
        ui.label(
            RichText::new(format!("{used_kb} / {total_kb} KB  (Free: {free_kb} KB)"))
                .monospace()
                .size(11.0),
        );
    });
    let w = ui.available_width().max(180.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 12.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 2.0, Color32::from_rgb(26, 32, 46));
    let filled = Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height()));
    p.rect_filled(filled, 2.0, fill);
}

pub fn show_memory_and_iso(
    ui: &mut egui::Ui,
    project: &mut StudioProject,
    pine: &mut PineUiState,
    logs: &mut Vec<String>,
) {
    let manifest_key = project.manifest_path.display().to_string();
    let needs_scan = pine
        .cached_disk_sizes
        .as_ref()
        .is_none_or(|(k, _, _, _)| k != &manifest_key);

    ui.horizontal_wrapped(|ui| {
        ui.heading("Memory & ISO Inspector");
        ui.separator();
        if ui.button("Refresh Disk Sizes").clicked() || needs_scan {
            let (elf_b, spu2_b, rpak_b) = scan_project_build_sizes(project);
            pine.cached_disk_sizes = Some((manifest_key, elf_b, spu2_b, rpak_b));
        }
        if ui
            .checkbox(&mut project.framebuffer_16bit, "16-bit FB+Z")
            .changed()
        {
            project.settings.fb_16bit = project.framebuffer_16bit;
        }
        egui::ComboBox::from_id_salt("mem_ee_profile")
            .selected_text(format!("{} MB EE", project.settings.ee_ram_profile.total_mb()))
            .show_ui(ui, |ui| {
                for prof in EeRamProfile::ALL {
                    ui.selectable_value(
                        &mut project.settings.ee_ram_profile,
                        prof,
                        prof.label(),
                    );
                }
            });
    });

    let (_, elf_b, spu2_b, rpak_b) = pine.cached_disk_sizes.clone().unwrap_or_default();
    let summary = compute_hardware_summary(project, elf_b, spu2_b, rpak_b);

    let ee_used = summary.ee.total_bytes.saturating_sub(summary.ee.free_bytes);
    let ee_mb = summary.ee.total_bytes / (1024 * 1024);
    draw_budget_bar(
        ui,
        &format!("{ee_mb} MB EE RAM:"),
        ee_used,
        summary.ee.total_bytes,
        Color32::from_rgb(70, 175, 245),
    );
    draw_budget_bar(
        ui,
        "2 MB SPU2 RAM:",
        summary.spu2.used_bytes,
        summary.spu2.total_bytes,
        Color32::from_rgb(165, 115, 245),
    );

    ui.add_space(4.0);
    let vram_used_kb = ((summary.vram.used_blocks as u32) * 256) / 1024;
    let vram_free_kb = summary.vram.free_bytes / 1024;
    ui.label(
        RichText::new(format!(
            "4 MB GS VRAM (512 Pages): {vram_used_kb} KB used | {vram_free_kb} KB free | Overflows: {}",
            summary.vram.overflow_count
        ))
        .monospace()
        .size(11.5)
        .color(if summary.vram.overflow_count == 0 {
            Color32::from_rgb(130, 235, 175)
        } else {
            Color32::from_rgb(255, 95, 95)
        }),
    );

    let bar_w = ui.available_width().max(200.0);
    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 22.0), Sense::hover());
    let painter = ui.painter_at(bar_rect);
    let total_f = summary.vram.total_blocks as f32;
    let mut x = bar_rect.left();
    for seg in &summary.vram.segments {
        let w = (seg.blocks as f32 / total_f) * bar_rect.width();
        let r = Rect::from_min_size(egui::pos2(x, bar_rect.top()), Vec2::new(w.max(1.0), bar_rect.height()));
        painter.rect_filled(r, 2.0, segment_color(seg.kind));
        if w > 54.0 {
            painter.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                &seg.label,
                egui::FontId::proportional(10.0),
                Color32::WHITE,
            );
        }
        x += w;
    }

    ui.add_space(4.0);
    ui.label(
        RichText::new(format!(
            "DVD ISO9660 Budget: ELF {} KB + data.rpak {} KB = {} sectors (2048 B) | {:.3}% of 4.7 GB DVD ({:.2}% CD)",
            summary.iso.elf_bytes / 1024,
            summary.iso.rpak_bytes / 1024,
            summary.iso.dvd_sectors,
            summary.iso.dvd_percent,
            summary.iso.cd_percent
        ))
        .monospace()
        .size(11.0)
        .color(Color32::from_rgb(190, 215, 240)),
    );

    ui.separator();
    ui.horizontal(|ui| {
        ui.label(RichText::new("PINE IPC:").strong());
        ui.add(egui::DragValue::new(&mut pine.port).range(1024..=65535));
        if ui.button("Poll PCSX2").clicked() {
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
                    logs.push(format!("[PINE OK] {} | {} | {:?}", pine.emu_version, pine.game_title, st));
                }
                Err(e) => {
                    pine.status_text = format!("Offline: {e}");
                    logs.push(format!("[PINE WARN] {e}"));
                }
            }
        }
        ui.label("EE 0x");
        ui.add(egui::TextEdit::singleline(&mut pine.probe_addr_hex).desired_width(70.0));
        ui.label(format!("= {}", pine.last_read_value));
    });
    ui.weak(format!(
        "Status: {} | Emulator: {} | Title: {}",
        pine.status_text, pine.emu_version, pine.game_title
    ));
}
