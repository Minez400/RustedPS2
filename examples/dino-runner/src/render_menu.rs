//! Clean, minimalist Chrome-inspired Title Menu (Iniciar / Configuracoes / Sair),
//! Pause modal, and authentic Game Over overlay.

use ps2::draw::{Color, Draw, DrawBatch};
use ps2::prelude::*;

use crate::atlas::{draw_batched, BIRD, CACTUS_LARGE, CACTUS_SMALL, RESTART_BTN};
use crate::game::{DinoGame, MenuScreen, GROUND_Y};

/// Palette derived smoothly from `game.night_blend` so live Day/Night preview looks seamless.
pub struct UiPalette {
    pub ink_tint: Rgba32,
    pub ink_muted: Rgba32,
    pub card_bg: Rgba32,
    pub card_border: Rgba32,
    pub row_sel_bg: Rgba32,
    pub accent: Rgba32,
    pub accent_text: Rgba32,
    pub mesa_far: Rgba32,
    pub mesa_near: Rgba32,
}

impl UiPalette {
    pub fn from_night(n: f32) -> Self {
        Self {
            ink_tint: lerp_color(rgb(83, 83, 83), rgb(232, 234, 237), n),
            ink_muted: lerp_color(rgb(122, 126, 134), rgb(154, 160, 166), n),
            card_bg: lerp_color(rgba(255, 255, 255, 0x7A), rgba(40, 43, 50, 0x7C), n),
            card_border: lerp_color(rgba(202, 206, 214, 0x80), rgba(84, 92, 108, 0x80), n),
            row_sel_bg: lerp_color(rgba(232, 240, 254, 0x80), rgba(56, 76, 108, 0x80), n),
            accent: lerp_color(rgba(52, 132, 235, 0x80), rgba(114, 178, 255, 0x80), n),
            accent_text: lerp_color(rgb(26, 115, 232), rgb(138, 180, 248), n),
            mesa_far: lerp_color(rgba(234, 234, 234, 0x80), rgba(38, 41, 49, 0x80), n),
            mesa_near: lerp_color(rgba(222, 222, 222, 0x80), rgba(46, 50, 60, 0x80), n),
        }
    }
}

/// Draws the clean flat desert diorama behind the Title Menu (zero 16-bit gradient banding!).
pub fn draw_menu_backdrop(
    batch: &mut DrawBatch<'_>,
    game: &DinoGame,
    atlas: TextureHandle,
    sw_f: f32,
    pal: &UiPalette,
) {
    if game.menu_fade <= 0.02 {
        return;
    }
    let fade = game.menu_fade;

    // Subtle flat distant desert mesas along the horizon
    let far = pal.mesa_far.with_alpha_f32(fade);
    let near = pal.mesa_near.with_alpha_f32(fade);
    let gy = GROUND_Y - 3.0;
    batch.rect(0.0, gy - 22.0, 116.0, 22.0, far);
    batch.rect(16.0, gy - 34.0, 68.0, 12.0, far);
    batch.rect(438.0, gy - 28.0, 136.0, 28.0, far);
    batch.rect(466.0, gy - 44.0, 80.0, 16.0, far);

    batch.rect(108.0, gy - 12.0, 88.0, 12.0, near);
    batch.rect(508.0, gy - 16.0, 132.0, 16.0, near);

    // Scenic cacti on the right ridge
    let prop_tint = pal.ink_tint.with_alpha_f32(fade * 0.78);
    draw_batched(batch, atlas, sw_f - 118.0, GROUND_Y - 47.0, 25.0, 47.0, CACTUS_LARGE[0], prop_tint);
    draw_batched(batch, atlas, sw_f - 90.0, GROUND_Y - 35.0, 17.0, 35.0, CACTUS_SMALL[2], prop_tint);
    draw_batched(batch, atlas, sw_f - 58.0, GROUND_Y - 35.0, 17.0, 35.0, CACTUS_SMALL[1], prop_tint);

    // Distant pterodactyl gliding smoothly across the upper sky
    let period = sw_f + 120.0;
    let raw = game.menu_t * 36.0;
    let q = (raw / period) as i32 as f32;
    let bx = sw_f + 50.0 - (raw - q * period);
    let wing = ((game.menu_t * 5.0) as usize) & 1;
    let bird_tint = pal.ink_tint.with_alpha_f32(fade * 0.42);
    draw_batched(batch, atlas, bx, 64.0, 36.0, 31.0, BIRD[wing], bird_tint);
}

/// Draws the minimalist Title Menu (`INICIAR`, `CONFIGURACOES`, `SAIR`) and sub-screens.
pub fn draw_title_menu_ui(game: &DinoGame, sw_f: f32, sh_f: f32, pal: &UiPalette) {
    let fade = game.menu_fade;
    if fade <= 0.04 {
        return;
    }

    let cx = sw_f * 0.5;
    let (card_w, card_h) = match game.menu_screen {
        MenuScreen::Main => (236.0, 118.0),
        MenuScreen::Settings => (328.0, 152.0),
        MenuScreen::Controls => (348.0, 152.0),
    };
    let card_x = cx - card_w * 0.5;
    let card_y = 132.0;

    Draw::batch(|d| {
        // Subtle 4-color accent bar under title
        let dots_x = cx - 34.0;
        let dots_y = 104.0;
        d.rect(dots_x, dots_y, 14.0, 3.0, rgba(66, 133, 244, 0x80).with_alpha_f32(fade));
        d.rect(dots_x + 18.0, dots_y, 14.0, 3.0, rgba(234, 67, 53, 0x80).with_alpha_f32(fade));
        d.rect(dots_x + 36.0, dots_y, 14.0, 3.0, rgba(251, 188, 5, 0x80).with_alpha_f32(fade));
        d.rect(dots_x + 54.0, dots_y, 14.0, 3.0, rgba(52, 168, 83, 0x80).with_alpha_f32(fade));

        // Clean card with soft drop shadow
        d.rect(card_x + 4.0, card_y + 4.0, card_w, card_h, Rgba32::BLACK.with_alpha_f32(0.14 * fade));
        d.panel(
            card_x,
            card_y,
            card_w,
            card_h,
            pal.card_bg.with_alpha_f32(0.95 * fade),
            pal.card_border.with_alpha_f32(fade),
        );

        // Selection highlight row
        if game.menu_screen != MenuScreen::Controls {
            let sel = if game.menu_screen == MenuScreen::Main {
                game.menu_cursor
            } else {
                game.settings_cursor
            };
            let row_y = card_y + 11.0 + (sel as f32) * 33.0;
            d.rect(card_x + 8.0, row_y, card_w - 16.0, 28.0, pal.row_sel_bg.with_alpha_f32(fade));
            d.rect(card_x + 8.0, row_y, 4.0, 28.0, pal.accent.with_alpha_f32(fade));
        }
    });

    let ink = pal.ink_tint.with_alpha_f32(fade);
    let muted = pal.ink_muted.with_alpha_f32(fade);
    let accent_t = pal.accent_text.with_alpha_f32(fade);
    let shadow_t = Rgba32::BLACK.with_alpha_f32(0.18 * fade);

    // Top-right authentic Chrome HI score + Memory Card badge
    if let crate::save::StorageStatus::IoError(code) = game.storage_status {
        text_right!(sw_f - 22.0, 20.0, muted, "HI {:05}  [MC:{}]", game.high_score, code);
    } else {
        text_right!(
            sw_f - 22.0,
            20.0,
            muted,
            "HI {:05}  [{}]",
            game.high_score,
            game.storage_status.short_label()
        );
    }

    // Hero title
    text_center!(cx + 2.0, 62.0, 2.5, shadow_t, "DINO RUNNER");
    text_center!(cx, 60.0, 2.5, ink, "DINO RUNNER");

    let pulse = (((game.menu_t * 5.0) as i32) & 1) == 0;
    let marker = if pulse { ">" } else { " " };

    match game.menu_screen {
        MenuScreen::Main => {
            let items = ["INICIAR", "CONFIGURACOES", "SAIR"];
            for (i, &label) in items.iter().enumerate() {
                let y = card_y + 20.0 + (i as f32) * 33.0;
                if i == game.menu_cursor {
                    text_center!(cx, y, 1.1, accent_t, "{} {} {}", marker, label, if pulse { "<" } else { " " });
                } else {
                    text_center!(cx, y, 1.0, ink, "{}", label);
                }
            }
            text_center!(cx, sh_f - 24.0, 1.0, muted, "[D-PAD] MOVER    [X] CONFIRMAR");
        }
        MenuScreen::Settings => {
            let items = [
                ("TEMA", game.theme_mode.label()),
                ("SOM", if game.muted { "MUDO" } else { "LIGADO" }),
                ("CONTROLES", "VER MAPA"),
                ("VOLTAR", "[O]"),
            ];
            for (i, &(label, value)) in items.iter().enumerate() {
                let y = card_y + 20.0 + (i as f32) * 33.0;
                let sel = i == game.settings_cursor;
                if sel {
                    text!(card_x + 18.0, y, accent_t, "{} {}", marker, label);
                } else {
                    text!(card_x + 30.0, y, ink, "{}", label);
                }
                let val_col = if sel { ink } else { muted };
                if sel && (i == 0 || i == 1) {
                    text_right!(card_x + card_w - 16.0, y, val_col, "< {} >", value);
                } else {
                    text_right!(card_x + card_w - 16.0, y, val_col, "{}", value);
                }
            }
            text_center!(cx, sh_f - 24.0, 1.0, muted, "[< >] ALTERAR    [X] SELECIONAR    [O] VOLTAR");
        }
        MenuScreen::Controls => {
            text_center!(cx, card_y + 14.0, 1.15, accent_t, "CONTROLES DUALSHOCK 2");
            text!(card_x + 18.0, card_y + 42.0, ink, "[X] / [CIMA]      PULAR (SOLTE = CURTO)");
            text!(card_x + 18.0, card_y + 62.0, ink, "[BAIXO] / [R2]    AGACHAR / QUEDA 3X");
            text!(card_x + 18.0, card_y + 82.0, ink, "[START]           PAUSAR PARTIDA");
            text!(card_x + 18.0, card_y + 102.0, ink, "[SELECT]          TELEMETRIA PS2");
            text_center!(cx, card_y + 128.0, 1.0, accent_t, "[X] OU [O] VOLTAR");
        }
    }
}

/// Draws the clean Pause modal overlay.
pub fn draw_pause_overlay(sw_f: f32, pal: &UiPalette) {
    let cx = sw_f * 0.5;
    Draw::batch(|d| {
        d.rect(cx - 146.0 + 4.0, 146.0 + 4.0, 292.0, 86.0, Rgba32::BLACK.with_alpha_f32(0.18));
        d.panel(cx - 146.0, 146.0, 292.0, 86.0, pal.card_bg, pal.card_border);
    });
    text_center!(cx, 162.0, 1.5, pal.ink_tint, "P A U S A D O");
    text_center!(cx, 194.0, 1.0, pal.accent_text, "[START / X] CONTINUAR");
    text_center!(cx, 212.0, 1.0, pal.ink_muted, "[O] VOLTAR AO MENU");
}

/// Draws the authentic Chrome Dino `G A M E   O V E R` header + circular Restart button icon.
pub fn draw_gameover_overlay(
    game: &DinoGame,
    atlas: TextureHandle,
    sw_f: f32,
    pal: &UiPalette,
) {
    let cx = sw_f * 0.5;
    let btn_x = cx - 18.0;
    let btn_y = 186.0;

    text_center!(cx, 146.0, 1.8, pal.ink_tint, "G A M E   O V E R");

    if game.new_record {
        text_center!(
            cx,
            168.0,
            1.0,
            Color::from_hex_rgb(0xE08A1E),
            "NOVO RECORDE: {:05}!",
            game.high_score
        );
    }

    Draw::batch(|d| {
        draw_batched(d, atlas, btn_x, btn_y, 36.0, 32.0, RESTART_BTN, pal.ink_tint);
    });

    text_center!(cx, 232.0, 1.0, pal.ink_muted, "[X] REINICIAR    [O] MENU INICIAL");
}
