//! Tela de Titulo 3D, Selecao de Fase com medalhas, Menu de Pausa e Controles estilo console PS2.

use ps2::prelude::*;

use crate::levels::{LEVELS, LEVEL_COUNT};
use crate::math::fmt_record_tenths as fmt_time_tenths;
use crate::save::{medal_label, SaveData};
use crate::world::World;

pub const TITLE_MENU_ITEMS: usize = 3;
pub const PAUSE_MENU_ITEMS: usize = 9;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Title,
    Playing,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TitleScreen {
    Main,
    Levels,
    Controls,
}

#[derive(Clone, Copy)]
pub struct TitleMenu {
    pub screen: TitleScreen,
    pub cursor: usize,
    pub level_cursor: usize,
}

impl TitleMenu {
    pub const fn new() -> Self {
        Self {
            screen: TitleScreen::Main,
            cursor: 0,
            level_cursor: 0,
        }
    }

    pub fn reset(&mut self, current_level: usize) {
        self.screen = TitleScreen::Main;
        self.cursor = 0;
        self.level_cursor = current_level % LEVEL_COUNT;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PauseScreen {
    Main,
    Levels,
    Controls,
}

#[derive(Clone, Copy)]
pub struct PauseMenu {
    pub screen: PauseScreen,
    pub main_cursor: usize,
    pub level_cursor: usize,
}

impl PauseMenu {
    pub const fn new() -> Self {
        Self {
            screen: PauseScreen::Main,
            main_cursor: 0,
            level_cursor: 0,
        }
    }

    pub fn open(&mut self, current_level: usize) {
        self.screen = PauseScreen::Main;
        self.main_cursor = 0;
        self.level_cursor = current_level % LEVEL_COUNT;
    }
}

#[derive(Clone, Copy)]
pub struct UiView {
    pub sw: f32,
    pub sh: f32,
    pub t: f32,
    pub audio_ready: bool,
    pub audio_muted: bool,
}

pub fn draw_title(world: &World, title: &TitleMenu, save: &SaveData, view: UiView) {
    match title.screen {
        TitleScreen::Main => draw_title_main(world, title, save, view),
        TitleScreen::Levels => {
            draw_rect(0.0, 0.0, view.sw, view.sh, rgba(2, 5, 16, 0x42));
            draw_level_select_panel(world, title.level_cursor, save, view, true);
        }
        TitleScreen::Controls => {
            draw_rect(0.0, 0.0, view.sw, view.sh, rgba(2, 5, 16, 0x56));
            draw_controls_panel(view.sw, view.sh);
        }
    }
}

fn draw_title_main(world: &World, title: &TitleMenu, save: &SaveData, view: UiView) {
    let (sw, sh, t, audio_ready, audio_muted) = (view.sw, view.sh, view.t, view.audio_ready, view.audio_muted);
    let pulse = 0.55 + 0.45 * sin(t * 6.0);
    let bob = sin(t * 2.2) * 3.0;

    let top_y = 24.0 + bob;
    text_center!(sw * 0.5 + 2.5, top_y + 2.5, 2.55, rgba(0, 0, 0, 0x70), "CUBE JUMPER");
    let title_col = lerp_color(rgb(130, 238, 255), WHITE, pulse * 0.35);
    text_center!(sw * 0.5, top_y, 2.55, title_col, "CUBE JUMPER");

    text_center!(
        sw * 0.5,
        top_y + 38.0,
        1.15,
        rgb(255, 224, 118),
        "PLATAFORMA 3D  //  PLAYSTATION 2"
    );

    let mut got_total = 0u32;
    let mut max_total = 0u32;
    let mut golds = 0u32;
    let mut k = 0;
    while k < LEVEL_COUNT {
        got_total += save.best_crystals[k];
        max_total += LEVELS[k].crystals.len() as u32;
        if save.best_medal[k] >= 3 {
            golds += 1;
        }
        k += 1;
    }

    let badge_w = 456.0;
    draw_panel(
        (sw - badge_w) * 0.5,
        88.0,
        badge_w,
        24.0,
        rgba(4, 10, 26, 0x5A),
        rgba(96, 224, 255, 0x56),
    );
    text_center!(
        sw * 0.5,
        94.0,
        1.04,
        rgb(190, 234, 255),
        "CRISTAIS {}/{}  |  OUROS {}/{}  |  {}  |  {} TEX",
        got_total,
        max_total,
        golds,
        LEVEL_COUNT,
        save.status.short_label(),
        world.assets.loaded_count
    );

    let mw = 352.0;
    let mh = 152.0;
    let mx = (sw - mw) * 0.5;
    let my = sh - mh - 48.0;

    draw_panel(mx, my, mw, mh, rgba(5, 11, 28, 0x70), rgba(96, 224, 255, 0x62));

    let items: [&str; TITLE_MENU_ITEMS] = ["JOGAR", "SELECIONAR FASE", "CONTROLES"];
    let y0 = my + 14.0;
    let row_h = 42.0;
    let mut i = 0;
    while i < TITLE_MENU_ITEMS {
        let y = y0 + (i as f32) * row_h;
        let sel = title.cursor == i;

        if sel {
            let border = lerp_color(CYAN, WHITE, pulse * 0.45);
            draw_panel(mx + 14.0, y, mw - 28.0, row_h - 6.0, rgba(20, 58, 118, 0x7A), border);
            draw_rect(mx + 14.0, y + 4.0, 5.0, row_h - 14.0, YELLOW);
        } else {
            draw_panel(mx + 14.0, y, mw - 28.0, row_h - 6.0, rgba(10, 18, 42, 0x48), rgba(44, 68, 118, 0x44));
        }

        let col = if sel { WHITE } else { rgb(190, 210, 236) };
        if sel {
            text_center!(sw * 0.5, y + 10.0, 1.32, col, "> {} <", items[i]);
        } else {
            text_center!(sw * 0.5, y + 10.0, 1.28, col, "{}", items[i]);
        }
        i += 1;
    }

    let som_lbl = if !audio_ready {
        "SOM: --"
    } else if audio_muted {
        "SOM: MUDO"
    } else {
        "SOM: ON"
    };
    draw_rect(0.0, sh - 34.0, sw, 34.0, rgba(4, 8, 22, 0x74));
    draw_line(0.0, sh - 34.0, sw, sh - 34.0, rgba(72, 168, 255, 0x54));
    text_center!(
        sw * 0.5,
        sh - 21.0,
        1.10,
        rgb(210, 230, 255),
        "[UP/DN] MOVER   [X/STA] CONFIRMAR   [TRI] {}",
        som_lbl
    );
}

pub fn draw_pause_menu(world: &World, menu: &PauseMenu, save: &SaveData, view: UiView) {
    draw_rect(0.0, 0.0, view.sw, view.sh, rgba(2, 5, 16, 0x56));
    match menu.screen {
        PauseScreen::Main => draw_pause_main(world, menu, save, view),
        PauseScreen::Levels => draw_level_select_panel(world, menu.level_cursor, save, view, false),
        PauseScreen::Controls => draw_controls_panel(view.sw, view.sh),
    }
}

fn draw_pause_main(world: &World, menu: &PauseMenu, save: &SaveData, view: UiView) {
    let (sw, sh, t, audio_ready, audio_muted) = (view.sw, view.sh, view.t, view.audio_ready, view.audio_muted);
    let mw = 472.0;
    let mh = 352.0;
    let mx = (sw - mw) * 0.5;
    let my = (sh - mh) * 0.5 - 6.0;
    let pulse = 0.55 + 0.45 * sin(t * 6.0);

    draw_panel(mx, my, mw, mh, rgba(6, 12, 30, 0x7B), rgba(96, 224, 255, 0x6E));
    text_center!(sw * 0.5, my + 12.0, 1.55, rgb(130, 238, 255), "PAUSADO");
    text_center!(
        sw * 0.5,
        my + 36.0,
        1.0,
        rgb(180, 210, 240),
        "{}   |   {}",
        LEVELS[world.level_idx].name,
        save.status.short_label()
    );

    let y0 = my + 56.0;
    let row_h = 29.0;
    let mut idx = 0;
    while idx < PAUSE_MENU_ITEMS {
        let y = y0 + (idx as f32) * row_h;
        let sel = menu.main_cursor == idx;

        if sel {
            let border = lerp_color(CYAN, WHITE, pulse * 0.45);
            draw_panel(mx + 16.0, y, mw - 32.0, row_h - 3.0, rgba(20, 56, 114, 0x7C), border);
            draw_rect(mx + 16.0, y + 3.0, 4.0, row_h - 9.0, YELLOW);
        } else {
            draw_panel(mx + 16.0, y, mw - 32.0, row_h - 3.0, rgba(10, 18, 42, 0x4C), rgba(40, 62, 108, 0x44));
        }

        let fg = if sel { WHITE } else { rgb(190, 212, 240) };
        let val_x = mx + mw - 28.0;
        let ly = y + 7.0;

        match idx {
            0 => text_scaled!(mx + 30.0, ly, 1.12, fg, "CONTINUAR"),
            1 => text_scaled!(mx + 30.0, ly, 1.12, fg, "REINICIAR FASE"),
            2 => {
                text_scaled!(mx + 30.0, ly, 1.12, fg, "SELECIONAR FASE");
                text_right_scaled!(val_x, ly, 1.05, rgb(140, 235, 255), "FASE {}/{} >", world.level_idx + 1, LEVEL_COUNT);
            }
            3 => {
                text_scaled!(mx + 30.0, ly, 1.12, fg, "NEVOA (FOG GS)");
                let (v, vc) = if world.lighting.fog_enabled {
                    ("LIGADA", GREEN)
                } else {
                    ("DESLIGADA", ORANGE)
                };
                text_right_scaled!(val_x, ly, 1.05, vc, "< {} >", v);
            }
            4 => {
                text_scaled!(mx + 30.0, ly, 1.12, fg, "AUDIO SINTETIZADOR");
                let (v, vc) = if !audio_ready {
                    ("INDISP.", ORANGE)
                } else if audio_muted {
                    ("MUDO", ORANGE)
                } else {
                    ("LIGADO", GREEN)
                };
                text_right_scaled!(val_x, ly, 1.05, vc, "< {} >", v);
            }
            5 => {
                text_scaled!(mx + 30.0, ly, 1.12, fg, "CAMERA (SENS / INV)");
                let inv = if world.invert_cam_x { "INV" } else { "NORM" };
                text_right_scaled!(val_x, ly, 1.02, rgb(255, 224, 118), "{} / {}", world.cam_sens_label(), inv);
            }
            6 => {
                text_scaled!(mx + 30.0, ly, 1.12, fg, "SALVAR NO MEMORY CARD");
                let col = if save.status.is_available() { GREEN } else { ORANGE };
                text_right_scaled!(val_x, ly, 1.02, col, "[{}]", save.status.short_label());
            }
            7 => {
                text_scaled!(mx + 30.0, ly, 1.12, fg, "CONTROLES");
                text_right_scaled!(val_x, ly, 1.05, rgb(170, 215, 255), "VER >");
            }
            _ => {
                text_scaled!(mx + 30.0, ly, 1.12, rgb(255, 195, 130), "VOLTAR A TELA DE TITULO");
            }
        }
        idx += 1;
    }

    text_center!(
        sw * 0.5,
        my + mh - 20.0,
        1.0,
        rgb(178, 208, 240),
        "[X] CONFIRMAR  [LT/RT] AJUSTAR  [TRI] INV CAM  [O/STA] VOLTAR"
    );
}

fn draw_level_select_panel(
    world: &World,
    cursor: usize,
    save: &SaveData,
    view: UiView,
    from_title: bool,
) {
    let (sw, sh, t) = (view.sw, view.sh, view.t);
    let mw = 560.0;
    let mh = 316.0;
    let mx = (sw - mw) * 0.5;
    let my = (sh - mh) * 0.5;
    let pulse = 0.55 + 0.45 * sin(t * 6.0);

    draw_panel(mx, my, mw, mh, rgba(6, 12, 30, 0x7A), rgba(96, 224, 255, 0x6E));
    text_center!(sw * 0.5, my + 14.0, 1.5, rgb(130, 238, 255), "SELECIONAR FASE");

    let y0 = my + 48.0;
    let card_h = 74.0;
    let mut i = 0;
    while i < LEVEL_COUNT {
        let y = y0 + (i as f32) * card_h;
        let sel = cursor == i;
        let def = &LEVELS[i];

        if sel {
            let border = lerp_color(CYAN, WHITE, pulse * 0.45);
            draw_panel(mx + 16.0, y, mw - 32.0, card_h - 8.0, rgba(20, 56, 114, 0x7C), border);
            draw_rect(mx + 16.0, y + 4.0, 5.0, card_h - 16.0, YELLOW);
        } else {
            draw_panel(mx + 16.0, y, mw - 32.0, card_h - 8.0, rgba(10, 18, 42, 0x52), rgba(40, 62, 108, 0x48));
        }

        let title_col = if sel { WHITE } else { rgb(195, 220, 248) };
        text_scaled!(mx + 30.0, y + 8.0, 1.24, title_col, "{}", def.name);
        text_scaled!(mx + 30.0, y + 29.0, 0.98, rgb(170, 200, 230), "{}", def.subtitle);

        let rec = fmt_time_tenths(save.best_time[i]);
        let medal = save.best_medal[i];
        let mcol = match medal {
            3 => YELLOW,
            2 => rgb(215, 228, 245),
            1 => ORANGE,
            _ => rgb(135, 155, 185),
        };
        text_scaled!(
            mx + 30.0,
            y + 46.0,
            0.98,
            rgb(130, 245, 255),
            "RECORDE: {}  |  CRISTAIS: {}/{}",
            rec.as_str(),
            save.best_crystals[i],
            def.crystals.len()
        );
        text_right_scaled!(
            mx + mw - 28.0,
            y + 46.0,
            1.02,
            mcol,
            "MEDALHA: {}",
            medal_label(medal)
        );

        if !from_title && i == world.level_idx {
            text_right_scaled!(mx + mw - 28.0, y + 10.0, 1.0, YELLOW, "ATUAL");
        } else if save.best_crystals[i] as usize >= def.crystals.len() {
            text_right_scaled!(mx + mw - 28.0, y + 10.0, 1.0, GREEN, "100%");
        }
        i += 1;
    }

    text_center!(
        sw * 0.5,
        my + mh - 24.0,
        1.04,
        rgb(185, 215, 245),
        "[UP/DN] ESCOLHER   [X] JOGAR FASE   [O] VOLTAR"
    );
}

fn draw_controls_panel(sw: f32, sh: f32) {
    let mw = 540.0;
    let mh = 312.0;
    let mx = (sw - mw) * 0.5;
    let my = (sh - mh) * 0.5;

    draw_panel(mx, my, mw, mh, rgba(6, 12, 30, 0x7B), rgba(96, 224, 255, 0x6E));
    text_center!(sw * 0.5, my + 14.0, 1.5, rgb(130, 238, 255), "CONTROLES DUALSHOCK 2");

    let rows: [(&str, &str); 9] = [
        ("ANALOGICO ESQ / D-PAD", "Mover cubo (relativo a camera)"),
        ("[X]  CRUZ", "Pular / Pulo duplo com giro no ar"),
        ("[QUADRADO]", "Dash rapido aereo ou no solo"),
        ("ANALOGICO DIR / L1 R1", "Orbitar e inclinar camera"),
        ("L2 / R2", "Aproximar e afastar zoom"),
        ("[O]  CIRCULO / R3", "Centralizar camera atras do cubo"),
        ("[START]", "Abrir menu de pausa / Fog / Save"),
        ("[SELECT]", "Reiniciar fase imediatamente"),
        ("[L3]", "Alternar overlay de debug / FPS"),
    ];

    let mut i = 0;
    while i < rows.len() {
        let y = my + 52.0 + (i as f32) * 24.0;
        text_scaled!(mx + 24.0, y, 1.02, rgb(255, 224, 118), "{}", rows[i].0);
        text_scaled!(mx + 236.0, y, 1.02, WHITE, "{}", rows[i].1);
        i += 1;
    }

    text_center!(
        sw * 0.5,
        my + mh - 24.0,
        1.08,
        GREEN,
        "[X] ou [O] VOLTAR"
    );
}
