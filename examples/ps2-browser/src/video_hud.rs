//! Full-screen PlayStation 2 Cinema Theater HUD renderer (timeline bar, quality pill, SPU2 volume).

use ps2::draw::Draw;
use ps2::prelude::*;

use crate::ui::{clip_prefix_utf8, draw_pill};
use crate::video_stream::{VideoQuality, VideoStreamPlayer};

/// Renders the full-screen 16:9 video frame and optional translucent YouTube Cinema HUD.
pub fn render_video_cinema(player: &VideoStreamPlayer, w: f32, h: f32) {
    Draw::rect(0.0, 0.0, w, h, rgb(8, 10, 16));

    // 16:9 widescreen fit centered inside screen
    let src_w = f32::from(player.width.max(1));
    let src_h = f32::from(player.height.max(1));
    let max_w = w - 24.0;
    let max_h = h - 84.0;
    let scale = (max_w / src_w).min(max_h / src_h);
    let draw_w = src_w * scale;
    let draw_h = src_h * scale;
    let vx = (w - draw_w) * 0.5;
    let vy = (h - draw_h) * 0.5 - 4.0;

    Draw::rect_outline(vx - 2.0, vy - 2.0, draw_w + 4.0, draw_h + 4.0, 2.0, rgb(38, 56, 90));
    if player.frames_decoded > 0 {
        if let Some(tex) = player.tex {
            draw_sprite_ex(
                tex,
                SpriteParams::at(vx, vy)
                    .size(draw_w, draw_h)
                    .uv(0, 0, player.width, player.height),
            );
        }
    } else if !player.ended {
        let pos = player.current_pos_secs();
        text_center!(
            w * 0.5,
            h * 0.5 - 10.0,
            1.0,
            CYAN,
            "CARREGANDO {} ({:02}:{:02})...",
            player.quality.label(),
            pos / 60,
            pos % 60
        );
        text_center!(
            w * 0.5,
            h * 0.5 + 8.0,
            1.0,
            rgb(160, 178, 206),
            "AGUARDE ~8S ENQUANTO O PROXY PREPARA O STREAM"
        );
    }

    if player.paused {
        draw_pill(w * 0.5 - 56.0, h * 0.5 - 16.0, 112.0, 32.0, rgba(12, 18, 32, 0x6E));
        text_center!(w * 0.5, h * 0.5 - 4.0, 1.0, YELLOW, "PAUSADO");
    } else if player.ended {
        draw_pill(w * 0.5 - 92.0, h * 0.5 - 16.0, 184.0, 32.0, rgba(12, 18, 32, 0x6E));
        text_center!(w * 0.5, h * 0.5 - 4.0, 1.0, GREEN, "FIM DO VIDEO - [O] VOLTAR");
    }

    if player.osd_timer > 0.0 && player.osd_len > 0 {
        draw_pill(w * 0.5 - 110.0, 36.0, 220.0, 22.0, rgba(14, 22, 40, 0x70));
        text_center!(w * 0.5, 43.0, 1.0, YELLOW, "{}", player.osd_str());
    }

    if player.show_hud || player.paused || player.ended || player.frames_decoded == 0 {
        render_top_bar(player, w);
        render_bottom_bar(player, w, h);
    }
}

fn render_top_bar(player: &VideoStreamPlayer, w: f32) {
    Draw::rect(0.0, 0.0, w, 28.0, rgba(10, 14, 24, 0x6E));
    draw_pill(8.0, 6.0, 42.0, 16.0, rgb(210, 36, 44));
    text_center!(29.0, 10.0, 1.0, WHITE, "LIVE");

    let q_col = match player.quality {
        VideoQuality::Low => rgb(56, 98, 152),
        VideoQuality::Med => rgb(28, 128, 86),
        VideoQuality::High => rgb(156, 68, 210),
    };
    draw_pill(56.0, 6.0, 44.0, 16.0, q_col);
    text_center!(78.0, 10.0, 1.0, WHITE, "{}", player.quality.short_tag());

    let audio_col = if player.audio.ready {
        rgb(24, 118, 152)
    } else {
        rgb(76, 84, 102)
    };
    draw_pill(106.0, 6.0, 68.0, 16.0, audio_col);
    text_center!(140.0, 10.0, 1.0, WHITE, "VOL {:>3}%", player.audio.volume);

    text!(182.0, 10.0, WHITE, "{}", clip_prefix_utf8(player.title_str(), 32));

    let avg_fps = if player.elapsed_secs > 0.5 {
        (player.frames_decoded as f32) / player.elapsed_secs
    } else {
        0.0
    };
    let kbps = if player.elapsed_secs > 0.5 {
        ((player.bytes_received as f32) / 1024.0) / player.elapsed_secs
    } else {
        0.0
    };
    text_right!(
        w - 10.0,
        10.0,
        rgb(170, 198, 232),
        "{}x{} {:.1}FPS {:.0}KB/S",
        player.width,
        player.height,
        avg_fps,
        kbps
    );
}

fn render_bottom_bar(player: &VideoStreamPlayer, w: f32, h: f32) {
    Draw::rect(0.0, h - 42.0, w, 42.0, rgba(10, 14, 24, 0x6E));

    // Timeline bar + current / total timestamps
    let pos = player.current_pos_secs();
    let dur = player.duration_secs;
    let bar_x = 14.0;
    let bar_y = h - 34.0;
    let bar_w = w - 138.0;
    Draw::rect(bar_x, bar_y, bar_w, 6.0, rgb(42, 52, 74));

    let frac = if dur > 0 {
        (pos as f32 / dur as f32).clamp(0.0, 1.0)
    } else if player.frames_decoded > 0 {
        1.0
    } else {
        0.0
    };
    let fill_w = (bar_w * frac).max(if frac > 0.0 { 4.0 } else { 0.0 });
    Draw::rect(bar_x, bar_y, fill_w, 6.0, rgb(224, 42, 48));
    if fill_w > 2.0 {
        Draw::rect(bar_x + fill_w - 3.0, bar_y - 2.0, 6.0, 10.0, WHITE);
    }

    if dur > 0 {
        text_right!(
            w - 12.0,
            bar_y - 1.0,
            WHITE,
            "{:02}:{:02}/{:02}:{:02}",
            pos / 60,
            pos % 60,
            dur / 60,
            dur % 60
        );
    } else {
        text_right!(w - 12.0, bar_y - 1.0, WHITE, "{:02}:{:02} LIVE", pos / 60, pos % 60);
    }

    // DualShock 2 controls legend
    text!(
        14.0,
        h - 17.0,
        rgb(198, 214, 238),
        "[X] PAUSE  [</>] +-15S  [L1/R1] +-60S  [^/v] VOL  [SQ] QUAL  [TRI] HUD  [O] SAIR"
    );
}
