//! HUD 480p em jogo: barra superior, combo de cristais, bussola da meta, banner de vitoria e toast de save.

use core::fmt::Write;
use ps2::prelude::*;

use crate::levels::{LEVELS, LEVEL_COUNT};
use crate::math::fmt_record_tenths;
use crate::menus::{draw_pause_menu, PauseMenu, UiView};
use crate::save::{medal_label, SaveData};
use crate::world::World;

fn draw_text_sh(x: f32, y: f32, scale: f32, color: Rgba32, s: &str) {
    text_scaled!(x + 1.5, y + 1.5, scale, rgba(0, 0, 0, 0x64), "{}", s);
    text_scaled!(x, y, scale, color, "{}", s);
}

fn draw_right_sh(right_x: f32, y: f32, scale: f32, color: Rgba32, s: &str) {
    text_right_scaled!(right_x + 1.5, y + 1.5, scale, rgba(0, 0, 0, 0x64), "{}", s);
    text_right_scaled!(right_x, y, scale, color, "{}", s);
}

pub fn draw_hud(world: &World, menu: &PauseMenu, save: &SaveData, view: UiView) {
    let (sw, sh, t) = (view.sw, view.sh, view.t);
    if world.paused {
        draw_pause_menu(world, menu, save, view);
        draw_save_toast(save, sw, sh);
        return;
    }

    let pw = sw - 28.0;
    let right_x = 14.0 + pw - 12.0;
    let def = &LEVELS[world.level_idx];
    let hud_y = if ps2::debug::Debug::is_visible() { 78.0 } else { 10.0 };

    draw_panel(14.0, hud_y, pw, 64.0, rgba(5, 10, 26, 0x64), rgba(96, 224, 255, 0x66));
    draw_text_sh(26.0, hud_y + 7.0, 1.3, rgb(120, 238, 255), def.name);

    let time_str = fmt_time_mmss(world.elapsed);
    let mut r1 = StackStr::<32>::new();
    let _ = write!(r1, "TEMPO: {}   {:.0}FPS", time_str.as_str(), fps());
    draw_right_sh(right_x, hud_y + 8.0, 1.25, rgb(245, 250, 255), r1.as_str());

    let mut cr_buf = StackStr::<22>::new();
    let _ = write!(cr_buf, "CRISTAIS: {}/{}", world.crystals_got, world.crystal_count);
    draw_text_sh(26.0, hud_y + 34.0, 1.18, rgb(130, 245, 255), cr_buf.as_str());

    let dj_ok = world.player.air_jumps > 0;
    let dj_lbl = if dj_ok { "2X:OK" } else { "2X:--" };
    let dj_col = if dj_ok { rgb(110, 255, 155) } else { rgb(155, 165, 185) };
    draw_text_sh(204.0, hud_y + 34.0, 1.15, dj_col, dj_lbl);

    draw_text_sh(278.0, hud_y + 34.0, 1.15, rgb(255, 228, 110), "DASH");
    let dash_ratio = world.dash_ready_ratio();
    draw_progress_bar(
        332.0,
        hud_y + 36.0,
        90.0,
        12.0,
        dash_ratio,
        rgb(16, 26, 52),
        if dash_ratio >= 0.99 { GREEN } else { ORANGE },
    );

    let mut spd = StackStr::<24>::new();
    let _ = write!(spd, "VEL:{:.1}  Y:{:.1}", world.speed_horiz(), world.player.pos[1]);
    draw_right_sh(right_x, hud_y + 34.0, 1.15, rgb(195, 225, 255), spd.as_str());

    // Badge pulsante de combo de cristais.
    if world.combo_count >= 2 && world.combo_timer > 0.0 {
        let pulse = 0.5 + 0.5 * sin(t * 9.0);
        let col = lerp_color(YELLOW, CYAN, pulse * 0.45);
        let cy = hud_y + 70.0;
        draw_panel(14.0, cy, 146.0, 26.0, rgba(16, 28, 54, 0x6E), col);
        text_scaled!(24.0, cy + 6.0, 1.16, col, "COMBO x{}!", world.combo_count);
    }

    // Bussola discreta para a meta quando o altar estiver fora da tela.
    if !world.won {
        draw_goal_compass(world, sw, sh);
    }

    // Mensagem contextual de gameplay.
    if world.msg_timer > 0.0 && !world.msg.as_str().is_empty() {
        let fade = world.msg_timer.min(1.0).clamp(0.0, 1.0);
        let ty = sh - 72.0;
        draw_panel(
            14.0,
            ty,
            pw,
            30.0,
            rgba(5, 10, 26, (fade * 108.0) as u8),
            rgba(96, 232, 255, (fade * 102.0) as u8),
        );
        text_center!(
            sw * 0.5,
            ty + 9.0,
            1.18,
            WHITE.with_alpha((fade * 128.0) as u8),
            "{}",
            world.msg.as_str()
        );
    }

    draw_rect(0.0, sh - 34.0, sw, 34.0, rgba(4, 8, 22, 0x74));
    draw_line(0.0, sh - 34.0, sw, sh - 34.0, rgba(72, 168, 255, 0x54));
    text_center!(
        sw * 0.5,
        sh - 21.0,
        1.10,
        rgb(210, 230, 255),
        "[L] MOVER  [X] PULAR x2  [SQ] DASH  [O] CAM  [STA] MENU"
    );

    if world.won {
        draw_win_banner(world, save, sw);
    }
    draw_save_toast(save, sw, sh);
}

fn draw_goal_compass(world: &World, sw: f32, sh: f32) {
    let dx = world.goal_pos[0] - world.player.pos[0];
    let dy = world.goal_pos[1] - world.player.pos[1];
    let dz = world.goal_pos[2] - world.player.pos[2];
    let dist = sqrt(dx * dx + dy * dy + dz * dz);
    if dist < 4.5 {
        return;
    }

    let on_screen = project_to_screen(world.goal_pos)
        .is_some_and(|xy| xy[0] >= 24.0 && xy[0] <= sw - 24.0 && xy[1] >= 78.0 && xy[1] <= sh - 44.0);
    if on_screen {
        return;
    }

    let fwd_x = -sin(world.cam_yaw);
    let fwd_z = -cos(world.cam_yaw);
    let right_x = cos(world.cam_yaw);
    let right_z = -sin(world.cam_yaw);

    let side = dx * right_x + dz * right_z;
    let ahead = dx * fwd_x + dz * fwd_z;
    let mut lbl = StackStr::<20>::new();
    let (bx, by) = if side < -0.5 {
        let _ = write!(lbl, "< META {:.0}M", dist);
        (14.0, sh * 0.5 - 12.0)
    } else if side > 0.5 {
        let _ = write!(lbl, "META {:.0}M >", dist);
        (sw - 126.0, sh * 0.5 - 12.0)
    } else if ahead < 0.0 {
        let _ = write!(lbl, "v META {:.0}M", dist);
        (sw * 0.5 - 56.0, sh - 104.0)
    } else {
        let _ = write!(lbl, "^ META {:.0}M", dist);
        (sw * 0.5 - 56.0, 82.0)
    };

    draw_panel(bx, by, 112.0, 22.0, rgba(16, 18, 38, 0x62), rgba(255, 220, 96, 0x6E));
    text_center!(bx + 56.0, by + 5.0, 0.98, YELLOW, "{}", lbl.as_str());
}

fn draw_win_banner(world: &World, save: &SaveData, sw: f32) {
    let mw = 548.0;
    let mh = 172.0;
    let mx = (sw - mw) * 0.5;
    let my = 92.0;
    draw_panel(mx, my, mw, mh, rgba(10, 18, 42, 0x7A), YELLOW);

    let title = if world.new_record {
        "FASE CONCLUIDA — NOVO RECORDE!"
    } else {
        "FASE CONCLUIDA!"
    };
    text_center!(sw * 0.5, my + 12.0, 1.38, YELLOW, "{}", title);

    let t_str = fmt_record_tenths(world.elapsed);
    let b_str = fmt_record_tenths(save.best_time[world.level_idx]);
    text_center!(
        sw * 0.5,
        my + 44.0,
        1.18,
        WHITE,
        "Tempo: {}  |  Recorde: {}  |  Cristais: {}/{}",
        t_str.as_str(),
        b_str.as_str(),
        world.crystals_got,
        world.crystal_count
    );

    let mcol = match world.earned_medal {
        3 => YELLOW,
        2 => rgb(215, 228, 245),
        _ => ORANGE,
    };
    let star = if world.crystals_got as usize >= world.crystal_count {
        "  |  100% CRISTAIS!"
    } else {
        ""
    };
    text_center!(
        sw * 0.5,
        my + 74.0,
        1.16,
        mcol,
        "MEDALHA: {}{}",
        medal_label(world.earned_medal),
        star
    );

    let mc_col = if save.status.is_available() { CYAN } else { ORANGE };
    text_center!(sw * 0.5, my + 104.0, 1.06, mc_col, "{}", save.status.win_label());

    let next_lbl = if world.level_idx + 1 < LEVEL_COUNT {
        "[X] PROXIMA FASE    [SELECT] REPETIR    [START] MENU"
    } else {
        "[X] VOLTAR A FASE 1    [SELECT] REPETIR    [START] MENU"
    };
    text_center!(sw * 0.5, my + 136.0, 1.12, GREEN, "{}", next_lbl);
}

pub fn draw_save_toast(save: &SaveData, sw: f32, sh: f32) {
    if save.toast_timer <= 0.0 || save.toast_msg.is_empty() {
        return;
    }
    let fade = save.toast_timer.min(1.0).clamp(0.0, 1.0);
    let tw = 248.0;
    let th = 26.0;
    let tx = sw - tw - 14.0;
    let ty = sh - 66.0;
    let border = if save.status.is_available() { GREEN } else { ORANGE };
    draw_panel(
        tx,
        ty,
        tw,
        th,
        rgba(6, 16, 32, (fade * 116.0) as u8),
        border.with_alpha((fade * 120.0) as u8),
    );
    text_center!(
        tx + tw * 0.5,
        ty + 7.0,
        1.0,
        WHITE.with_alpha((fade * 128.0) as u8),
        "{}",
        save.toast_msg
    );
}
