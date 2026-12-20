//! Modals for Context Menu, Transfer Progress, Preview/Save Inspector, OSK, and Delete.

use ps2::prelude::*;

use crate::browser::{BrowserApp, ACTION_ITEMS};
use crate::i18n::TextId;
use crate::osk::{OskPurpose, OSK_COLS, OSK_ROWS};
use crate::transfer::TransferMode;
use crate::ui_theme::{clip_text, BG_ROW_SEL, BORDER_ACCENT, BORDER_DIM, MODAL_BG};

pub fn render_modals(app: &mut BrowserApp, w: f32, h: f32) {
    if app.job.active {
        draw_transfer_modal(app, w, h);
    } else if app.editor.active {
        crate::ui_editor::render_text_editor(app, w, h);
    } else if app.osk.active {
        draw_osk_modal(app, w, h);
    } else if app.dropdown.active {
        crate::ui_dropdown::render_dropdown(app, w, h);
    } else if app.menu.active {
        draw_action_menu(app, w, h);
    } else if app.preview.active {
        crate::ui_preview::render_preview(app, w, h);
    } else if app.confirm_delete {
        draw_delete_modal(app, w, h);
    } else if let Some(slot) = app.confirm_format_mc {
        draw_format_mc_modal(slot, w, h);
    } else if app.confirm_format_hdd {
        draw_format_hdd_modal(w, h);
    } else if app.hw_info {
        draw_hw_info_modal(app, w, h);
    }
}

fn draw_action_menu(app: &BrowserApp, w: f32, h: f32) {
    let mw = 296.0;
    let mh = 276.0;
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    draw_panel(mx, my, mw, mh, MODAL_BG, CYAN);
    text_shadow!(mx + 16.0, my + 12.0, CYAN, "{}", app.i18n.t(TextId::ActionMenuTitle));
    draw_rect(mx + 12.0, my + 29.0, mw - 24.0, 1.0, BORDER_ACCENT);

    for (i, &(_, label_id)) in ACTION_ITEMS.iter().enumerate() {
        let ry = my + 36.0 + (i as f32) * 19.0;
        let sel = i == app.menu.cursor;
        if sel {
            draw_rect(mx + 12.0, ry, mw - 24.0, 18.0, BG_ROW_SEL);
            draw_rect(mx + 12.0, ry, 3.0, 18.0, YELLOW);
        }
        text!(
            mx + 22.0,
            ry + 4.0,
            if sel { WHITE } else { GRAY },
            "{}",
            app.i18n.t(label_id)
        );
    }

    text!(
        mx + 16.0,
        my + mh - 20.0,
        YELLOW,
        "{}",
        app.i18n.t(TextId::ActionCloseHint)
    );
}

fn draw_transfer_modal(app: &BrowserApp, w: f32, h: f32) {
    let mw = 430.0;
    let mh = 136.0;
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    let (title, accent) = match app.job.mode {
        TransferMode::Copy => ("COPIANDO ARQUIVOS...", CYAN),
        TransferMode::Move => ("MOVENDO / RENOMEANDO...", GREEN),
        TransferMode::Delete => ("EXCLUINDO ITENS...", RED),
    };
    draw_panel(mx, my, mw, mh, MODAL_BG, accent);
    text_shadow!(mx + 18.0, my + 14.0, accent, "{}", title);

    text!(
        mx + 18.0,
        my + 38.0,
        WHITE,
        "{} -> {}  |  {}",
        app.job.src_dev.prefix(),
        app.job.dst_dev.prefix(),
        clip_text(app.job.current_label(), 28)
    );

    let ratio = if app.job.bytes_total > 0 {
        (app.job.bytes_done as f32 / app.job.bytes_total as f32).clamp(0.0, 1.0)
    } else if app.job.items_total > 0 {
        (app.job.items_done as f32 / app.job.items_total as f32).clamp(0.0, 1.0)
    } else {
        1.0
    };
    draw_progress_bar(mx + 18.0, my + 60.0, mw - 36.0, 16.0, ratio, rgb(22, 32, 50), accent);

    text!(
        mx + 18.0,
        my + 86.0,
        CYAN,
        "Itens: {}/{}  |  {} / {} KB ({:.0}%)",
        app.job.items_done,
        app.job.items_total,
        app.job.bytes_done / 1024,
        app.job.bytes_total / 1024,
        ratio * 100.0
    );
    text!(mx + 18.0, my + 110.0, YELLOW, "[O] Cancelar transferencia");
}

fn draw_osk_modal(app: &BrowserApp, w: f32, h: f32) {
    let mw = 468.0;
    let mh = 228.0;
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    draw_panel(mx, my, mw, mh, MODAL_BG, CYAN);

    let hdr = match app.osk.purpose {
        OskPurpose::NewFolder => "NOVA PASTA",
        OskPurpose::NewFile => "NOVO ARQUIVO TEXTO",
        OskPurpose::Rename => "RENOMEAR ITEM",
        OskPurpose::ExternalPath => "ABRIR CAMINHO EXTERNO",
    };
    let case = if app.osk.uppercase { "ABC" } else { "abc" };
    text_shadow!(mx + 16.0, my + 12.0, CYAN, "{}  [L2: {}]", hdr, case);

    draw_panel(mx + 16.0, my + 32.0, mw - 32.0, 28.0, rgb(18, 26, 44), BORDER_ACCENT);
    text!(mx + 24.0, my + 41.0, WHITE, "{}_", crate::ui_theme::clip_text_tail(app.osk.text(), 66));

    let start_x = mx + 18.0;
    let start_y = my + 72.0;
    for r in 0..OSK_ROWS {
        for c in 0..OSK_COLS {
            let kx = start_x + (c as f32) * 36.0;
            let ky = start_y + (r as f32) * 28.0;
            let sel = r == app.osk.row && c == app.osk.col;
            let bg = if sel { BG_ROW_SEL } else { rgb(22, 30, 48) };
            let bd = if sel { YELLOW } else { BORDER_DIM };
            draw_panel(kx, ky, 33.0, 24.0, bg, bd);

            let key = app.osk.key_at(r, c);
            match key {
                b'\x08' => text!(kx + 5.0, ky + 7.0, ORANGE, "DEL"),
                b'\x0D' => text!(kx + 8.0, ky + 7.0, GREEN, "OK"),
                b'\x1B' => text!(kx + 5.0, ky + 7.0, RED, "ESC"),
                b' ' => text!(kx + 12.0, ky + 7.0, GRAY, "_"),
                _ => {
                    let s = [key];
                    let ch = core::str::from_utf8(&s).unwrap_or("?");
                    text!(kx + 12.0, ky + 7.0, WHITE, "{}", ch);
                }
            }
        }
    }

    text!(
        mx + 16.0,
        my + mh - 20.0,
        YELLOW,
        "[X] Digitar  [#] Apagar  [Start] Confirmar  [O] Cancelar"
    );
}

fn draw_delete_modal(app: &BrowserApp, w: f32, h: f32) {
    let mw = 410.0;
    let mh = 114.0;
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    draw_panel(mx, my, mw, mh, MODAL_BG, RED);
    text_shadow!(mx + 20.0, my + 16.0, RED, "CONFIRMAR EXCLUSAO RECURSIVA");
    let marked = app.pane().marked_count();
    if marked > 0 {
        text!(mx + 20.0, my + 44.0, WHITE, "Excluir {} item(ns) marcado(s) e subpastas?", marked);
    } else if let Some(it) = app.pane().selected_item() {
        text!(mx + 20.0, my + 44.0, WHITE, "Excluir '{}' ?", clip_text(it.name_str(), 32));
    }
    text!(mx + 20.0, my + 80.0, YELLOW, "[X] Confirmar exclusao    [O] Cancelar");
}

fn draw_format_mc_modal(slot: usize, w: f32, h: f32) {
    let mw = 420.0;
    let mh = 114.0;
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    draw_panel(mx, my, mw, mh, MODAL_BG, RED);
    text_shadow!(mx + 20.0, my + 16.0, RED, "FORMATAR MEMORY CARD (MC{}:)", slot);
    text!(mx + 20.0, my + 44.0, WHITE, "ATENCAO: apaga TODOS os saves do slot {}!", slot + 1);
    text!(mx + 20.0, my + 80.0, YELLOW, "[X] Confirmar Formatacao    [O] Cancelar");
}

fn draw_format_hdd_modal(w: f32, h: f32) {
    let mw = 440.0;
    let mh = 122.0;
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    draw_panel(mx, my, mw, mh, MODAL_BG, RED);
    text_shadow!(mx + 20.0, my + 16.0, RED, "FORMATAR HD INTERNO EM APA (HDD0:)");
    text!(mx + 20.0, my + 44.0, WHITE, "ATENCAO: apaga TODAS as particoes do HD!");
    text!(mx + 20.0, my + 62.0, GRAY, "Cria tabela APA (__mbr, __system, __common...).");
    text!(mx + 20.0, my + 90.0, YELLOW, "[X] Confirmar Formatacao    [O] Cancelar");
}

fn draw_hw_info_modal(app: &BrowserApp, w: f32, h: f32) {
    let mw = 460.0;
    let mh = 242.0;
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    draw_panel(mx, my, mw, mh, MODAL_BG, CYAN);
    text_shadow!(mx + 18.0, my + 14.0, CYAN, "INFO DO HARDWARE PS2");
    draw_rect(mx + 14.0, my + 32.0, mw - 28.0, 1.0, BORDER_ACCENT);

    text!(
        mx + 18.0,
        my + 44.0,
        WHITE,
        "EE RAM: {} MB ({} KB livres) | VRAM livre: {} KB",
        ps2::system::System::ram_mb(),
        free_ram_kb(),
        free_vram_kb()
    );
    #[cfg(target_arch = "mips")]
    match ps2::system::System::romver() {
        Ok(rom) => {
            let (maj, min) = rom.version_digits();
            text!(
                mx + 18.0,
                my + 66.0,
                WHITE,
                "ROMVER: {}.{:02} ({:?}) | FPS: {:.1}",
                maj,
                min,
                rom.region(),
                fps()
            );
        }
        Err(_) => {
            text!(mx + 18.0, my + 66.0, WHITE, "ROMVER: indisponivel | FPS: {:.1}", fps());
        }
    }
    #[cfg(not(target_arch = "mips"))]
    text!(mx + 18.0, my + 66.0, WHITE, "ROMVER: host preview | FPS: {:.1}", fps());
    match app.iop_info {
        Some(iop) => text!(
            mx + 18.0,
            my + 90.0,
            GREEN,
            "IOP (rps2-core.irx): {} KB livre / {} KB total",
            iop.free_iop_ram / 1024,
            iop.total_iop_ram / 1024
        ),
        None => text!(mx + 18.0, my + 90.0, GRAY, "IOP (rps2-core.irx): nao carregado"),
    }
    text!(mx + 18.0, my + 114.0, YELLOW, "USB mass:/  -> {:?}", app.usb_status);
    text!(mx + 18.0, my + 136.0, YELLOW, "HDD hdd0:/  -> {:?}", app.hdd_status);
    let pfs = if app.mounted_pfs_len > 0 { app.mounted_pfs_str() } else { "(nenhuma)" };
    text!(mx + 18.0, my + 158.0, CYAN, "PFS pfs0:/  -> {}", pfs);
    let mc0_k = app.mc_infos[0].map(|i| i.free_clusters).unwrap_or(0);
    let mc1_k = app.mc_infos[1].map(|i| i.free_clusters).unwrap_or(0);
    text!(mx + 18.0, my + 180.0, GREEN, "MC0 livre: {} KB | MC1 livre: {} KB", mc0_k, mc1_k);
    text!(mx + 18.0, my + 212.0, YELLOW, "[O / X] Fechar");
}
