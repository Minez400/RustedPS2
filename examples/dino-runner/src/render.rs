//! Faithful Chrome Dino 2D renderer using single-lock `Draw::batch` and white-ink tint inversion.

use ps2::draw::{Color, Draw, DrawBatch};
use ps2::prelude::*;
use ps2::screen::Screen;

use crate::atlas::{
    draw_batched, moon_width, BIRD, CACTUS_LARGE, CACTUS_SMALL, CLOUD, DINO_BLINK, DINO_CRASH,
    DINO_DUCK, DINO_IDLE, DINO_RUN, HORIZON_BUMP, HORIZON_DIP, MOON_PHASES, STARS,
};
use crate::game::{DinoGame, GamePhase, Obstacle, ObstacleKind, DINO_X, GROUND_Y};
use crate::render_menu::{
    draw_gameover_overlay, draw_menu_backdrop, draw_pause_overlay, draw_title_menu_ui, UiPalette,
};

/// Fast positive modulo `[0, period)` avoiding libm software `fmodf` on PS2 R5900.
#[inline]
fn wrap_pos(x: f32, period: f32, inv_period: f32) -> f32 {
    let q = (x * inv_period) as i32 as f32;
    let mut r = x - q * period;
    if r < 0.0 {
        r += period;
    } else if r >= period {
        r -= period;
    }
    r
}

/// Deterministic Chrome-like horizon tile pattern (`0` flat, `1` bump, `2` dip) over 16 tiles (1024px).
const HORIZON_PATTERN: [u8; 16] = [0, 0, 1, 0, 0, 0, 2, 0, 0, 1, 0, 0, 0, 0, 2, 0];

fn draw_night_sky(batch: &mut DrawBatch<'_>, game: &DinoGame, atlas: TextureHandle) {
    if game.night_blend <= 0.03 {
        return;
    }
    let night_tint = rgb(232, 234, 237).with_alpha_f32(game.night_blend * 0.88);
    let star_tint = rgb(220, 226, 236).with_alpha_f32(game.night_blend * 0.72);

    // Twinkling pixel-art Chrome stars (3 variants)
    for (i, s) in game.stars.iter().enumerate() {
        let twinkle = ((game.run_anim_t * 0.35 + game.menu_t * 1.4 + i as f32) as usize) & 3;
        let col = if twinkle == 0 {
            star_tint.with_alpha_f32(game.night_blend * 0.32)
        } else {
            star_tint
        };
        draw_batched(batch, atlas, s.x, s.y, 9.0, 9.0, STARS[s.variant], col);
    }

    // 7-phase Chrome Moon
    let phase = game.moon_phase % 7;
    let mw = moon_width(phase);
    draw_batched(batch, atlas, game.moon_x, 62.0, mw, 40.0, MOON_PHASES[phase], night_tint);
}

fn draw_horizon(
    batch: &mut DrawBatch<'_>,
    game: &DinoGame,
    atlas: TextureHandle,
    sw_f: f32,
    fg_solid: Rgba32,
    ink_tint: Rgba32,
    pebble_col: Rgba32,
    sx: f32,
    sy: f32,
) {
    // Baseline sits 4px above GROUND_Y so Dino feet & cactus roots sit firmly on desert sand
    let gy = GROUND_Y - 4.0 + sy;
    let tile_w = 64.0;
    let total_period = tile_w * (HORIZON_PATTERN.len() as f32);
    let scroll = wrap_pos(game.world_dist, total_period, 1.0 / total_period);
    let first_tile = (scroll / tile_w) as usize;
    let frac = scroll - (first_tile as f32) * tile_w;

    for slot in 0..12 {
        let tile_x = (slot as f32) * tile_w - frac + sx;
        if tile_x >= sw_f {
            break;
        }
        let clipped_end = (tile_x + tile_w).min(sw_f);
        if clipped_end <= 0.0 {
            continue;
        }
        let pat = HORIZON_PATTERN[(first_tile + slot) % HORIZON_PATTERN.len()];
        match pat {
            1 if clipped_end - tile_x >= 62.0 => {
                draw_batched(batch, atlas, tile_x, gy - 8.0, 64.0, 14.0, HORIZON_BUMP, ink_tint);
            }
            2 if clipped_end - tile_x >= 62.0 => {
                draw_batched(batch, atlas, tile_x, gy - 8.0, 64.0, 14.0, HORIZON_DIP, ink_tint);
            }
            _ => {
                batch.line(tile_x.max(0.0), gy, clipped_end, gy, fg_solid);
            }
        }

        // Irregular authentic Chrome sand pebbles below the horizon
        let hash = ((first_tile + slot).wrapping_mul(37)) & 7;
        let px1 = tile_x + 8.0 + (hash as f32) * 3.0;
        let px2 = tile_x + 36.0 + ((hash ^ 3) as f32) * 2.5;
        if px1 + 8.0 < sw_f {
            let w1 = if (hash & 1) == 0 { 6.0 } else { 3.0 };
            batch.rect(px1, gy + 5.0 + (hash % 3) as f32 * 2.0, w1, 1.0, pebble_col);
        }
        if px2 + 5.0 < sw_f {
            batch.rect(px2, gy + 10.0 + (hash % 2) as f32 * 2.0, 2.0, 1.0, pebble_col);
        }
    }
}

fn draw_obstacle(
    batch: &mut DrawBatch<'_>,
    atlas: TextureHandle,
    obs: &Obstacle,
    ink_tint: Rgba32,
    sx: f32,
    sy: f32,
) {
    let x = obs.x + sx;
    let y = obs.y + sy;
    match obs.kind {
        ObstacleKind::CactusSmall => {
            for i in 0..(obs.count as usize) {
                let v = (obs.variants[i] as usize) % 3;
                let h_off = if i == 1 && obs.count > 1 { 2.0 } else { 0.0 };
                draw_batched(
                    batch,
                    atlas,
                    x + (i as f32) * 17.0,
                    y + h_off,
                    17.0,
                    35.0 - h_off,
                    CACTUS_SMALL[v],
                    ink_tint,
                );
            }
        }
        ObstacleKind::CactusLarge => {
            for i in 0..(obs.count as usize) {
                let v = (obs.variants[i] as usize) % 3;
                let h_off = if i == 1 && obs.count > 1 { 3.0 } else { 0.0 };
                draw_batched(
                    batch,
                    atlas,
                    x + (i as f32) * 25.0,
                    y + h_off,
                    25.0,
                    47.0 - h_off,
                    CACTUS_LARGE[v],
                    ink_tint,
                );
            }
        }
        ObstacleKind::Pterodactyl => {
            draw_batched(batch, atlas, x, y, 46.0, 40.0, BIRD[obs.wing_frame], ink_tint);
        }
    }
}

pub fn draw_game(game: &DinoGame, atlas: TextureHandle, sw: u16, sh: u16) {
    let sw_f = sw as f32;
    let sh_f = sh as f32;

    // Exact Chromium Day (#F7F7F7 / #535353) <-> Night (#202124 / #E8EAED) palette inversion
    let bg = lerp_color(
        Color::from_hex_rgb(0xF7F7F7),
        Color::from_hex_rgb(0x202124),
        game.night_blend,
    );
    let fg_solid = lerp_color(rgb(83, 83, 83), Color::from_hex_rgb(0xE8EAED), game.night_blend);
    let ink_tint = lerp_color(
        rgb(83, 83, 83),
        rgb(232, 234, 237),
        game.night_blend,
    );
    let cloud_tint = lerp_color(
        rgb(212, 212, 212),
        rgb(95, 99, 104),
        game.night_blend,
    );
    let pebble_col = lerp_color(rgb(138, 138, 138), rgb(132, 138, 148), game.night_blend);
    let hi_text = lerp_color(
        rgb(117, 117, 117),
        rgb(154, 160, 166),
        game.night_blend,
    );
    let pal = UiPalette::from_night(game.night_blend);

    // Subtle impact shake on crash
    let (sx, sy) = if game.shake_timer > 0.0 {
        let k = (game.shake_timer * 48.0) as i32;
        (
            if (k & 1) == 0 { 3.0 } else { -3.0 },
            if (k & 2) == 0 { 2.0 } else { -2.0 },
        )
    } else {
        (0.0, 0.0)
    };

    Screen::clear(bg);

    // Single-lock 2D sprite & primitive batch for optimal PS2 GIF DMA throughput
    Draw::batch(|d| {
        draw_menu_backdrop(d, game, atlas, sw_f, &pal);
        draw_night_sky(d, game, atlas);

        // Parallax Chrome clouds
        for c in &game.clouds {
            draw_batched(d, atlas, c.x + sx, c.y + sy, 46.0, 14.0, CLOUD, cloud_tint);
        }

        // Authentic Chrome desert horizon (with bumps, dips & pebbles)
        draw_horizon(d, game, atlas, sw_f, fg_solid, ink_tint, pebble_col, sx, sy);

        // Subtle desert dust puffs
        for p in &game.dust {
            if !p.active {
                continue;
            }
            let ratio = (p.life / p.max_life).clamp(0.0, 1.0);
            let a = (ratio * 64.0) as u8;
            let col = lerp_color(rgba(110, 110, 110, a), rgba(196, 204, 216, a), game.night_blend);
            d.rect(p.x + sx, p.y + sy, p.size, p.size, col);
        }

        // Obstacles (varied cacti clusters & flapping pterodactyls)
        for obs in &game.obstacles {
            if obs.active {
                draw_obstacle(d, atlas, obs, ink_tint, sx, sy);
            }
        }

        // T-Rex sprite (exact 44x47 or 59x47 ducking, pixel-crisp Day & Night inversion!)
        let run_idx = (game.run_anim_t as usize) & 1;
        let (uv, w) = match game.phase {
            GamePhase::TitleMenu => {
                if game.blink_timer < 0.0 {
                    (DINO_BLINK, 44.0)
                } else {
                    (DINO_IDLE, 44.0)
                }
            }
            GamePhase::GameOver => (DINO_CRASH, 44.0),
            GamePhase::Intro => (DINO_IDLE, 44.0),
            GamePhase::Playing | GamePhase::Paused => {
                if game.ducking {
                    (DINO_DUCK[run_idx], 59.0)
                } else if !game.on_ground {
                    (DINO_IDLE, 44.0)
                } else {
                    (DINO_RUN[run_idx], 44.0)
                }
            }
        };
        draw_batched(d, atlas, DINO_X + sx, game.dino_y + sy, w, 47.0, uv, ink_tint);
    });

    // Title Menu UI (or fade-out during Intro)
    if game.phase == GamePhase::TitleMenu || game.phase == GamePhase::Intro {
        draw_title_menu_ui(game, sw_f, sh_f, &pal);
        return;
    }

    // Authentic Chrome top-right score HUD (`HI 00000  00000` with 4-flash 100-pt milestone blink)
    let show_milestone = game.milestone_flash > 0.0;
    let blink_on = !show_milestone || (((game.milestone_flash * 5.0) as i32) & 1) == 0;
    let score_y = 20.0;

    if game.high_score > 0 {
        text_right!(sw_f - 86.0, score_y, hi_text, "HI {:05}", game.high_score);
    }
    if blink_on {
        let shown = if show_milestone { game.milestone_score } else { game.score };
        text_right!(sw_f - 22.0, score_y, ink_tint, "{:05}", shown);
    }

    // Minimalist bottom controls hint (keeps gameplay screen super clean like Chrome!)
    match game.phase {
        GamePhase::Playing => {
            let hint = hi_text.with_alpha_f32(0.75);
            if Debug::is_visible() {
                text_right!(sw_f - 22.0, 36.0, hint, "{:.1}X", game.speed_multiplier());
            }
            text!(
                22.0,
                sh_f - 24.0,
                hint,
                "[X/CIMA] PULAR   [BAIXO/R2] AGACHAR   [START] PAUSAR"
            );
        }
        GamePhase::Paused => draw_pause_overlay(sw_f, &pal),
        GamePhase::GameOver => draw_gameover_overlay(game, atlas, sw_f, &pal),
        GamePhase::TitleMenu | GamePhase::Intro => {}
    }
}
