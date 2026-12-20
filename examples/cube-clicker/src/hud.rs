//! PlayStation 2 OSDSYS-inspired high-readability HUD, toggleable shop modal, achievements/rebirth menu, and cinema overlay.

use core::fmt::Write;
use ps2::prelude::*;

use crate::format::{fmt_cubos, fmt_rate, fmt_time, with_alpha, StackStr};
use crate::game::{
    BuyBulk, GameState, ACHIEVEMENTS, ACHIEVEMENT_COUNT, REBIRTH_THRESHOLD, SHOP_VISIBLE_ROWS,
    UPGRADES, UPGRADE_COUNT,
};

/// Draws right-aligned scaled bitmap text using exact built-in font advance (`6px * scale`).
fn draw_right_scaled(right_x: f32, y: f32, scale: f32, color: Rgba32, s: &str) {
    text_right_scaled!(right_x, y, scale, color, "{}", s);
}

pub fn draw_hud(game: &GameState, sw: f32, sh: f32, audio_ready: bool) {
    if game.cinema_mode {
        draw_cinema_overlay(game, sw, sh);
        return;
    }

    if game.paused {
        draw_pause_modal(game, sw, sh, audio_ready);
        return;
    }

    if game.shop_open {
        draw_shop_modal(game, sw, sh);
        return;
    }

    draw_top_bar(game, sw);
    draw_active_banners(game, sw);
    draw_event_toast(game, sw, sh);
    draw_footer(game, sw, sh);
}

fn draw_cinema_overlay(game: &GameState, sw: f32, sh: f32) {
    let theme = game.theme();
    if game.golden_active {
        let blink = 0.55 + 0.45 * sin(game.play_secs * 8.0);
        let col = with_alpha(YELLOW, (blink * 128.0) as u8);
        text_center!(sw * 0.5, 22.0, 1.4, col, "CUBO DOURADO! [SQ] CAPTURAR");
    }
    let cubos_txt = fmt_cubos(game.cubos);
    text_scaled!(
        18.0,
        sh - 30.0,
        1.25,
        with_alpha(theme.core, 0x64),
        "CUBOS: {}",
        cubos_txt.as_str()
    );
    draw_right_scaled(
        sw - 18.0,
        sh - 30.0,
        1.2,
        with_alpha(GRAY, 0x60),
        "[SEL] MOSTRAR HUD",
    );
}

fn draw_top_bar(game: &GameState, sw: f32) {
    let theme = game.theme();
    let pw = sw - 32.0;
    let px = 16.0;
    let py = 12.0;
    let ph = 100.0;
    let right_x = px + pw - 12.0;

    draw_panel(px, py, pw, ph, rgba(5, 10, 26, 0x6A), with_alpha(theme.accent, 0x6A));

    // Row 1: Evolution title + prestige/achievements badge.
    text_scaled!(px + 12.0, py + 8.0, 1.25, theme.accent, "{}", game.evolution_name());
    let mut badge = StackStr::<28>::new();
    if game.prestige_stars > 0 {
        let _ = write!(badge, "* {} ESTRELAS", game.prestige_stars);
        draw_right_scaled(right_x, py + 8.0, 1.25, YELLOW, badge.as_str());
    } else {
        let _ = write!(badge, "TROF {}/{}", game.achievement_count(), ACHIEVEMENT_COUNT);
        draw_right_scaled(right_x, py + 8.0, 1.25, rgb(175, 232, 255), badge.as_str());
    }

    // Row 2: Large Cubos counter on the left + CPS / Click Power on the right.
    let cubos = fmt_cubos(game.cubos);
    let main_scale = if cubos.as_str().len() > 8 { 1.9 } else { 2.25 };
    text_scaled!(px + 12.0, py + 30.0, main_scale, WHITE, "{} CUBOS", cubos.as_str());

    let cps = fmt_rate(game.cps());
    let cpc = fmt_rate(game.click_power());
    let mut cps_buf = StackStr::<28>::new();
    let _ = write!(cps_buf, "POR SEG: +{}/s", cps.as_str());
    draw_right_scaled(right_x, py + 29.0, 1.25, CYAN, cps_buf.as_str());

    let mut cpc_buf = StackStr::<28>::new();
    let _ = write!(cpc_buf, "CLIQUE: +{}", cpc.as_str());
    draw_right_scaled(right_x, py + 47.0, 1.25, rgb(175, 232, 255), cpc_buf.as_str());

    // Row 3: Combo + Crystal Resonance bar.
    let res_ready = game.resonance >= 1.0 && game.overdrive_timer <= 0.0;
    let bar_fill = if game.overdrive_timer > 0.0 {
        MAGENTA
    } else if res_ready {
        YELLOW
    } else {
        theme.accent
    };
    let bar_ratio = if game.overdrive_timer > 0.0 {
        (game.overdrive_timer / 10.0).clamp(0.0, 1.0)
    } else {
        game.resonance.clamp(0.0, 1.0)
    };

    if game.combo_count >= 2 {
        let mult = fmt_rate(game.combo_multiplier());
        text_scaled!(px + 12.0, py + 66.0, 1.2, YELLOW, "COMBO {} (x{})", game.combo_count, mult.as_str());
    } else {
        text_scaled!(px + 12.0, py + 66.0, 1.2, rgb(175, 192, 220), "RESSONANCIA DE CRISTAL");
    }

    let mut res_txt = StackStr::<28>::new();
    if res_ready {
        let _ = write!(res_txt, "[SQ] SOBRECARGA x3!");
        draw_right_scaled(right_x, py + 66.0, 1.2, YELLOW, res_txt.as_str());
    } else if game.overdrive_timer > 0.0 {
        let _ = write!(res_txt, "SOBRECARGA {:.1}s", game.overdrive_timer);
        draw_right_scaled(right_x, py + 66.0, 1.2, MAGENTA, res_txt.as_str());
    } else {
        let pct = (bar_ratio * 100.0 + 0.5) as u32;
        let _ = write!(res_txt, "{}%", pct);
        draw_right_scaled(right_x, py + 66.0, 1.2, theme.accent, res_txt.as_str());
    }

    draw_progress_bar(px + 12.0, py + 83.0, pw - 24.0, 10.0, bar_ratio, rgb(14, 22, 46), bar_fill);
}

fn draw_active_banners(game: &GameState, sw: f32) {
    let mut y = 120.0;
    if game.golden_active {
        let pulse = 0.65 + 0.35 * sin(game.play_secs * 9.0);
        let border = lerp_color(ORANGE, YELLOW, pulse);
        let bw = 396.0;
        let bx = (sw - bw) * 0.5;
        draw_panel(bx, y, bw, 30.0, rgba(34, 24, 6, 0x70), border);
        text_center!(
            sw * 0.5,
            y + 9.0,
            1.3,
            YELLOW,
            "CUBO DOURADO! [SQ] ({:.1}s)",
            game.golden_timer
        );
        y += 36.0;
    }
    if game.golden_bonus_timer > 0.0 {
        let bw = 396.0;
        let bx = (sw - bw) * 0.5;
        draw_panel(bx, y, bw, 28.0, rgba(36, 20, 4, 0x68), ORANGE);
        text_center!(
            sw * 0.5,
            y + 8.0,
            1.25,
            YELLOW,
            "FRENESI DOURADO x7! ({:.1}s)",
            game.golden_bonus_timer
        );
    }
}

fn draw_shop_modal(game: &GameState, sw: f32, sh: f32) {
    draw_rect(0.0, 0.0, sw, sh, rgba(2, 4, 14, 0x62));

    let theme = game.theme();
    let mw = 604.0;
    let mh = 420.0;
    let mx = (sw - mw) * 0.5;
    let my = (sh - mh) * 0.5;
    let right_x = mx + mw - 14.0;

    draw_panel(mx, my, mw, mh, rgba(6, 12, 30, 0x7A), theme.accent);

    // Header: Title + current Cubos + bulk toggle.
    text_scaled!(mx + 14.0, my + 12.0, 1.45, WHITE, "LOJA DE CRISTAIS");

    let cubos = fmt_cubos(game.cubos);
    let mut header_right = StackStr::<36>::new();
    let _ = write!(header_right, "{} CUBOS  [SQ] {}", cubos.as_str(), game.buy_bulk.label());
    draw_right_scaled(right_x, my + 13.0, 1.25, YELLOW, header_right.as_str());

    draw_line(mx + 12.0, my + 38.0, mx + mw - 12.0, my + 38.0, with_alpha(theme.accent, 0x56));

    // Scroll indicator line.
    let first_shown = game.shop_scroll + 1;
    let last_shown = (game.shop_scroll + SHOP_VISIBLE_ROWS).min(UPGRADE_COUNT);
    let up_hint = if game.shop_scroll > 0 { "^" } else { " " };
    let dn_hint = if last_shown < UPGRADE_COUNT { "v" } else { " " };
    text_scaled!(
        mx + 14.0,
        my + 43.0,
        1.1,
        CYAN,
        "ITENS {}-{} DE {}  {} {}",
        first_shown,
        last_shown,
        UPGRADE_COUNT,
        up_hint,
        dn_hint
    );

    let cps = fmt_rate(game.cps());
    let mut cps_line = StackStr::<28>::new();
    let _ = write!(cps_line, "CPS ATUAL: +{}/s", cps.as_str());
    draw_right_scaled(right_x, my + 43.0, 1.1, rgb(170, 230, 255), cps_line.as_str());

    // 5 large, high-contrast upgrade rows.
    let row_y0 = my + 60.0;
    let row_h = 52.0;
    let row_w = mw - 24.0;
    let mut slot = 0usize;
    while slot < SHOP_VISIBLE_ROWS {
        let idx = game.shop_scroll + slot;
        if idx >= UPGRADE_COUNT {
            break;
        }
        let meta = UPGRADES[idx];
        let y = row_y0 + (slot as f32) * row_h;
        let selected = game.selected == idx;
        let qty = game.effective_buy_qty(idx);
        let cost = game.item_cost(idx, qty);
        let can_buy = game.can_afford_selected_bulk(idx);

        let bg = if selected {
            rgba(18, 42, 92, 0x7A)
        } else {
            rgba(8, 16, 40, 0x56)
        };
        let border = if selected {
            if can_buy { GREEN } else { theme.accent }
        } else {
            rgba(36, 58, 114, 0x4C)
        };
        draw_panel(mx + 12.0, y, row_w, row_h - 4.0, bg, border);

        let name_col = if selected { WHITE } else { lerp_color(WHITE, meta.color, 0.35) };
        let prefix = if selected { ">" } else { " " };
        text_scaled!(mx + 20.0, y + 6.0, 1.35, name_col, "{} {}", prefix, meta.name);

        let cost_str = fmt_cubos(cost);
        let cost_col = if can_buy { GREEN } else { rgb(170, 178, 198) };
        let mut price_buf = StackStr::<24>::new();
        if game.buy_bulk == BuyBulk::Max && can_buy {
            let _ = write!(price_buf, "+{}  {}", qty, cost_str.as_str());
        } else if game.buy_bulk != BuyBulk::X1 {
            let _ = write!(price_buf, "x{}  {}", qty, cost_str.as_str());
        } else {
            let _ = write!(price_buf, "{}", cost_str.as_str());
        }
        draw_right_scaled(mx + 12.0 + row_w - 10.0, y + 6.0, 1.35, cost_col, price_buf.as_str());

        let rate_str = fmt_rate(meta.rate * game.global_multiplier() * game.active_event_multiplier());
        let unit = if meta.is_click { "/cliq" } else { "/s" };
        text_scaled!(
            mx + 34.0,
            y + 24.0,
            1.15,
            rgb(185, 205, 232),
            "+{}{}   |   Possui: {}",
            rate_str.as_str(),
            unit,
            game.owned[idx]
        );

        let (cur_mod, next_mark) = game.next_milestone_progress(idx);
        let mut mark_buf = StackStr::<22>::new();
        let _ = write!(mark_buf, "Marco {}/{}", cur_mod, next_mark);
        draw_right_scaled(mx + 12.0 + row_w - 10.0, y + 24.0, 1.15, meta.color, mark_buf.as_str());

        let prog = ((game.cubos / cost.max(1.0)) as f32).clamp(0.0, 1.0);
        draw_progress_bar(
            mx + 18.0,
            y + row_h - 10.0,
            row_w - 12.0,
            4.0,
            prog,
            rgb(14, 22, 46),
            if can_buy { GREEN } else { meta.color },
        );
        slot += 1;
    }

    // Inspector panel for the highlighted upgrade.
    let idx = game.selected;
    let meta = UPGRADES[idx];
    let iy = row_y0 + (SHOP_VISIBLE_ROWS as f32) * row_h + 4.0;
    draw_panel(mx + 12.0, iy, row_w, 54.0, rgba(9, 18, 44, 0x70), with_alpha(meta.color, 0x62));
    text_scaled!(mx + 22.0, iy + 8.0, 1.25, WHITE, "{}", meta.desc);

    let bonus_txt = if meta.is_click { "+50% a cada 10" } else { "+25% a cada 10" };
    draw_right_scaled(mx + 12.0 + row_w - 10.0, iy + 8.0, 1.15, meta.color, bonus_txt);

    if meta.is_click {
        let bonus_pct = (game.owned[0] / 10) * 50;
        text_scaled!(
            mx + 22.0,
            iy + 29.0,
            1.15,
            CYAN,
            "Sinergia: +4% do CPS  |  Bonus atual: +{}%",
            bonus_pct
        );
    } else {
        let prod = game.upgrade_cps(idx);
        let total_cps = game.cps();
        if prod > 0.0 && total_cps > 0.0 {
            let pct = ((prod / total_cps) * 100.0 + 0.5) as u32;
            let p_str = fmt_rate(prod);
            text_scaled!(
                mx + 22.0,
                iy + 29.0,
                1.15,
                CYAN,
                "Producao deste cristal: +{}/s ({}% do total)",
                p_str.as_str(),
                pct
            );
        } else {
            text_scaled!(
                mx + 22.0,
                iy + 29.0,
                1.15,
                rgb(175, 190, 215),
                "Aperte [X] para construir este cristal"
            );
        }
    }

    // Status message or controls bar at the bottom of the shop modal.
    let fy = my + mh - 28.0;
    if game.event_timer > 0.0 && !game.event_msg.as_str().is_empty() {
        let col = if game.event_priority == 0 {
            rgb(255, 130, 130)
        } else {
            GREEN
        };
        text_center!(sw * 0.5, fy, 1.18, col, "{}", game.event_msg.as_str());
    } else {
        text_center!(
            sw * 0.5,
            fy,
            1.2,
            rgb(195, 222, 255),
            "[X] COMPRAR   [UP/DN] ITEM   [SQ] QTD   [TRI/O] FECHAR"
        );
    }
}

fn draw_event_toast(game: &GameState, sw: f32, sh: f32) {
    if game.event_timer <= 0.0 || game.event_msg.as_str().is_empty() {
        return;
    }
    let fade = (game.event_timer.min(1.0)).clamp(0.0, 1.0);
    let accent = if game.event_priority >= 4 {
        YELLOW
    } else if game.event_priority == 0 {
        rgb(255, 110, 110)
    } else {
        game.theme().accent
    };
    let border = with_alpha(accent, (fade * 104.0) as u8);
    let pw = sw - 32.0;
    let ty = sh - 74.0;
    draw_panel(16.0, ty, pw, 32.0, rgba(5, 10, 26, (fade * 108.0) as u8), border);
    text_center!(
        sw * 0.5,
        ty + 10.0,
        1.2,
        with_alpha(WHITE, (fade * 128.0) as u8),
        "{}",
        game.event_msg.as_str()
    );
}

fn draw_footer(game: &GameState, sw: f32, sh: f32) {
    draw_rect(0.0, sh - 36.0, sw, 36.0, rgba(4, 8, 22, 0x74));
    draw_line(0.0, sh - 36.0, sw, sh - 36.0, rgba(64, 156, 255, 0x52));
    let shop_ready = game.any_affordable();
    let label = if shop_ready {
        "[X] CLICAR   [TRI] LOJA!   [SQ] BONUS   [STA] MENU"
    } else {
        "[X] CLICAR   [TRI] LOJA   [SQ] BONUS   [STA] MENU"
    };
    let col = if shop_ready { rgb(170, 255, 195) } else { rgb(195, 220, 252) };
    text_center!(sw * 0.5, sh - 22.0, 1.25, col, "{}", label);
}

fn draw_pause_modal(game: &GameState, sw: f32, sh: f32, audio_ready: bool) {
    draw_rect(0.0, 0.0, sw, sh, rgba(2, 4, 12, 0x62));

    let mw = 580.0;
    let mh = 396.0;
    let mx = (sw - mw) * 0.5;
    let my = (sh - mh) * 0.5;
    let theme = game.theme();
    draw_panel(mx, my, mw, mh, rgba(8, 14, 34, 0x7A), theme.accent);

    if game.pause_tab == 0 {
        draw_pause_stats_tab(game, sw, mx, my, mw, audio_ready);
    } else {
        draw_pause_achievements_tab(game, sw, mx, my, mw);
    }
}

fn draw_pause_stats_tab(game: &GameState, sw: f32, mx: f32, my: f32, mw: f32, audio_ready: bool) {
    let theme = game.theme();
    let right_x = mx + mw - 20.0;
    text_center!(sw * 0.5, my + 16.0, 1.45, WHITE, "NUCLEO PS2 // ESTATISTICAS");
    draw_line(mx + 16.0, my + 46.0, mx + mw - 16.0, my + 46.0, with_alpha(theme.accent, 0x56));

    let run_str = fmt_cubos(game.run_cubos);
    let life_str = fmt_cubos(game.lifetime_cubos);
    let time_str = fmt_time(game.play_secs);
    let mult_str = fmt_rate(game.global_multiplier());

    let ly = my + 58.0;
    let step = 28.0;

    text_scaled!(mx + 20.0, ly, 1.25, rgb(180, 196, 222), "Cubos (Run / Total):");
    let mut b1 = StackStr::<32>::new();
    let _ = write!(b1, "{} / {}", run_str.as_str(), life_str.as_str());
    draw_right_scaled(right_x, ly, 1.25, WHITE, b1.as_str());

    text_scaled!(mx + 20.0, ly + step, 1.25, rgb(180, 196, 222), "Cliques / Maior Combo:");
    let mut b2 = StackStr::<32>::new();
    let _ = write!(b2, "{} / x{}", game.total_clicks, game.best_combo);
    draw_right_scaled(right_x, ly + step, 1.25, CYAN, b2.as_str());

    text_scaled!(mx + 20.0, ly + step * 2.0, 1.25, rgb(180, 196, 222), "Dourados / Renascimentos:");
    let mut b3 = StackStr::<32>::new();
    let _ = write!(b3, "{} / {}", game.golden_caught, game.rebirth_count);
    draw_right_scaled(right_x, ly + step * 2.0, 1.25, YELLOW, b3.as_str());

    let ach_bonus = game.achievement_count() * 5;
    text_scaled!(
        mx + 20.0,
        ly + step * 3.0,
        1.25,
        rgb(180, 196, 222),
        "Conquistas (+{}% Global):",
        ach_bonus
    );
    let mut b4 = StackStr::<16>::new();
    let _ = write!(b4, "{}/{}", game.achievement_count(), ACHIEVEMENT_COUNT);
    draw_right_scaled(right_x, ly + step * 3.0, 1.25, GREEN, b4.as_str());

    text_scaled!(mx + 20.0, ly + step * 4.0, 1.25, rgb(180, 196, 222), "Tempo / Multiplicador:");
    let mut b5 = StackStr::<28>::new();
    let _ = write!(b5, "{} (x{})", time_str.as_str(), mult_str.as_str());
    draw_right_scaled(right_x, ly + step * 4.0, 1.25, WHITE, b5.as_str());

    let audio_lbl = if !audio_ready {
        "INATIVO"
    } else if game.audio_muted {
        "MUDO"
    } else {
        "SPU2 ON"
    };
    text_scaled!(mx + 20.0, ly + step * 5.0, 1.25, rgb(180, 196, 222), "Telemetria PS2:");
    let mut b6 = StackStr::<36>::new();
    let _ = write!(b6, "{:.0} FPS  {}KB  {}", fps(), free_vram_kb(), audio_lbl);
    draw_right_scaled(right_x, ly + step * 5.0, 1.25, rgb(155, 225, 255), b6.as_str());

    let sep_y = ly + step * 6.0 + 4.0;
    draw_line(mx + 16.0, sep_y, mx + mw - 16.0, sep_y, with_alpha(theme.accent, 0x48));

    let pending = game.pending_rebirth_stars();
    let req_str = fmt_cubos(REBIRTH_THRESHOLD);
    if pending > 0 && game.confirm_rebirth {
        let pulse = 0.6 + 0.4 * sin(game.play_secs * 10.0);
        text_center!(
            sw * 0.5,
            sep_y + 18.0,
            1.25,
            lerp_color(ORANGE, YELLOW, pulse),
            "[O] CONFIRMAR RENASCIMENTO! (+{} Estrelas)",
            pending
        );
    } else if pending > 0 {
        text_center!(
            sw * 0.5,
            sep_y + 18.0,
            1.2,
            YELLOW,
            "[O] RENASCER AGORA: +{} Estrelas (+25% cada)",
            pending
        );
    } else {
        text_center!(
            sw * 0.5,
            sep_y + 18.0,
            1.2,
            rgb(170, 182, 206),
            "Renascimento desbloqueia com {} cubos na run",
            req_str.as_str()
        );
    }

    text_center!(
        sw * 0.5,
        sep_y + 58.0,
        1.15,
        CYAN,
        "[L1/R1] Conquistas   [SQ] Tema: {}   [TRI] Som: {}",
        theme.name,
        if game.audio_muted { "MUDO" } else { "ON" }
    );
    text_center!(
        sw * 0.5,
        sep_y + 88.0,
        1.2,
        GREEN,
        "[X] Resetar Camera     [START] Voltar ao Jogo"
    );
}

fn draw_pause_achievements_tab(game: &GameState, sw: f32, mx: f32, my: f32, mw: f32) {
    let theme = game.theme();
    let unlocked = game.achievement_count();
    text_center!(
        sw * 0.5,
        my + 16.0,
        1.35,
        YELLOW,
        "CONQUISTAS PS2 ({}/{}  +{}% GLOBAL)",
        unlocked,
        ACHIEVEMENT_COUNT,
        unlocked * 5
    );
    draw_line(mx + 16.0, my + 44.0, mx + mw - 16.0, my + 44.0, with_alpha(theme.accent, 0x56));

    let y0 = my + 52.0;
    let row_h = 46.0;
    let col_w = 270.0;
    let mut i = 0;
    while i < ACHIEVEMENT_COUNT {
        let col_idx = i % 2;
        let row_idx = i / 2;
        let cx = mx + 14.0 + (col_idx as f32) * (col_w + 12.0);
        let cy = y0 + (row_idx as f32) * row_h;
        let done = game.has_achievement(i);
        let ach = ACHIEVEMENTS[i];

        let bg = if done { rgba(18, 44, 78, 0x76) } else { rgba(8, 14, 34, 0x56) };
        let border = if done { YELLOW } else { rgba(44, 62, 102, 0x4E) };
        draw_panel(cx, cy, col_w, 41.0, bg, border);

        let tag = if done { "[OK]" } else { "[--]" };
        let title_col = if done { WHITE } else { rgb(175, 185, 205) };
        let hint_col = if done { CYAN } else { rgb(140, 152, 178) };
        text_scaled!(cx + 8.0, cy + 5.0, 1.15, title_col, "{} {}", tag, ach.name);
        text_scaled!(cx + 8.0, cy + 23.0, 1.05, hint_col, "{}", ach.hint);
        i += 1;
    }

    text_center!(
        sw * 0.5,
        my + 338.0,
        1.15,
        CYAN,
        "[L1/R1] Estatisticas   [SQ] Tema: {}   [TRI] Som: {}",
        theme.name,
        if game.audio_muted { "MUDO" } else { "ON" }
    );
    text_center!(sw * 0.5, my + 366.0, 1.2, GREEN, "[START] Voltar ao Jogo");
}