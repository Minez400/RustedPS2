#![no_std]
#![no_main]

//! PlayStation 2 Media Player — Audio (`.wav`, `.ads`, `.vag` via `Music` SPU2 AutoDMA)
//! & Video (`.ps2vid`, `.avi` MJPEG + synced PCM audio).

mod player;

use core::fmt::Write;

use player::{scan_host_media, MediaEntry, VideoRuntime, VideoScratch, MAX_ENTRIES};
use ps2::prelude::*;

static UI_FONT_BYTES: &[u8] = include_bytes!("../assets/ui.ps2font");
static VIDEO_SCRATCH: StaticSlot<VideoScratch> = StaticSlot::new(VideoScratch::new());
static VIDEO_RUNTIME: StaticSlot<VideoRuntime> = StaticSlot::new(VideoRuntime::new());

fn draw_text(font: FontHandle, x: f32, y: f32, color: Rgba32, msg: &str) {
    Draw::batch(|d| {
        d.text_styled(font, x, y, TextStyle::new(color), msg);
    });
}

fn draw_fmt(font: FontHandle, x: f32, y: f32, color: Rgba32, args: core::fmt::Arguments<'_>) {
    Draw::batch(|d| {
        d.text_styled_fmt(font, x, y, TextStyle::new(color), args);
    });
}

#[ps2::main(resolution = "640x448", depth = 16, audio = true)]
fn main() {
    let font = try_load_font_pinned("media_ui", UI_FONT_BYTES).unwrap_or(FontHandle::DEFAULT);
    let scratch = VIDEO_SCRATCH.take().expect("video scratch initialized once");
    let video = VIDEO_RUNTIME.take().expect("video runtime initialized once");

    let mut entries = [MediaEntry::EMPTY; MAX_ENTRIES];
    let mut entry_count = scan_host_media(&mut entries);
    let mut cursor = 0usize;
    let mut active_audio_name = StackStr::<48>::new();
    let mut muted = false;
    let mut vol = 0.85_f32;
    let mut status = StackStr::<64>::new();
    let _ = status.write_str("Coloque .wav/.ads/.ps2vid/.avi na pasta do ELF.");

    while next_frame() {
        let (sw, sh) = screen_size();
        let (w, h) = (sw as f32, sh as f32);
        let p = pad(0);
        let d = dt();

        if video.is_open() {
            if p.just_pressed(Btn::Circle) {
                video.stop();
            } else if p.just_pressed(Btn::Cross) {
                video.playing = !video.playing;
            } else if p.just_pressed(Btn::Triangle) {
                video.fullscreen = !video.fullscreen;
            }
            video.step(d, scratch);
        } else {
            if entry_count > 0 {
                if p.nav_just_pressed(Btn::Up) {
                    cursor = (cursor + entry_count - 1) % entry_count;
                    Synth::play(SynthPreset::Click);
                }
                if p.nav_just_pressed(Btn::Down) {
                    cursor = (cursor + 1) % entry_count;
                    Synth::play(SynthPreset::Click);
                }
                if p.just_pressed(Btn::Cross) {
                    let item = entries[cursor];
                    status.clear();
                    if item.kind.is_audio() {
                        match Music::play(item.path.as_str(), true) {
                            Ok(()) => {
                                Music::set_volume(if muted { 0.0 } else { vol });
                                active_audio_name = item.name;
                                let _ = status.write_str("Reproduzindo audio no SPU2.");
                            }
                            Err(_) => {
                                let _ = status.write_str("Erro ao abrir arquivo de audio.");
                            }
                        }
                    } else {
                        Music::stop();
                        active_audio_name.clear();
                        if !video.open(item.path.as_str(), item.kind) {
                            status = video.status;
                        }
                    }
                }
            }
            if p.just_pressed(Btn::Square) {
                entry_count = scan_host_media(&mut entries);
                cursor = cursor.min(entry_count.saturating_sub(1));
                status.clear();
                let _ = status.write_str("Lista atualizada (host:).");
            }
            if p.just_pressed(Btn::Triangle) {
                if Music::is_playing() {
                    Music::pause();
                } else {
                    Music::resume();
                }
            }
            if p.just_pressed(Btn::Circle) {
                Music::stop();
                active_audio_name.clear();
            }
            if p.just_pressed(Btn::L1) {
                Music::seek_secs((Music::position_secs() - 5.0).max(0.0));
            }
            if p.just_pressed(Btn::R1) {
                Music::seek_secs(Music::position_secs() + 5.0);
            }
            if p.just_pressed(Btn::Select) {
                muted = !muted;
                Music::set_volume(if muted { 0.0 } else { vol });
            }
            if p.just_pressed(Btn::L2) {
                vol = (vol - 0.1).max(0.0);
                if !muted {
                    Music::set_volume(vol);
                }
            }
            if p.just_pressed(Btn::R2) {
                vol = (vol + 0.1).min(1.0);
                if !muted {
                    Music::set_volume(vol);
                }
            }
        }

        // Render
        Draw::batch(|b| {
            b.rect_gradient(0.0, 0.0, w, h, rgb(8, 12, 26), rgb(16, 24, 46));
        });

        if video.is_open() {
            if video.tex != TextureHandle::INVALID {
                let (vx, vy, vw, vh) = if video.fullscreen {
                    (0.0, 0.0, w, h)
                } else {
                    (80.0, 48.0, w - 160.0, h - 120.0)
                };
                Sprite::new(video.tex)
                    .at(vx, vy)
                    .size(vw, vh)
                    .tint(Color::NEUTRAL_TINT)
                    .draw();
            }
            if !video.fullscreen {
                draw_panel(12.0, h - 46.0, w - 24.0, 34.0, rgb(12, 20, 40), CYAN);
                draw_fmt(
                    font,
                    22.0,
                    h - 36.0,
                    WHITE,
                    format_args!(
                        "{}x{} @ {:.0}fps | Frame {} | [X] {}  [Tri] Tela Cheia  [O] Voltar",
                        video.width,
                        video.height,
                        video.fps,
                        video.frames_shown,
                        if video.playing { "Pausar" } else { "Continuar" }
                    ),
                );
            }
            continue;
        }

        draw_panel(12.0, 10.0, w - 24.0, 32.0, rgb(14, 24, 48), CYAN);
        draw_text(font, 24.0, 18.0, CYAN, "RustedPS2 Media Player");
        draw_fmt(
            font,
            w - 210.0,
            18.0,
            if muted { ORANGE } else { GREEN },
            format_args!("Vol: {}%{}", (vol * 100.0) as i32, if muted { " (Mudo)" } else { "" }),
        );

        // File list panel
        draw_panel(12.0, 50.0, w - 24.0, 244.0, rgb(12, 18, 36), rgb(64, 108, 168));
        if entry_count == 0 {
            draw_text(font, 28.0, 80.0, YELLOW, "Nenhum arquivo de midia encontrado em host:.");
            draw_text(font, 28.0, 108.0, WHITE, "Formatos suportados:");
            draw_text(font, 40.0, 132.0, GREEN, "- Audio SPU2: .wav (PCM 16-bit), .ads (ADPCM estereo), .vag");
            draw_text(font, 40.0, 154.0, CYAN, "- Video: .ps2vid (MJPEG/PCM) e .avi (MJPEG + PCM)");
            draw_text(font, 28.0, 190.0, GRAY, "Dica: converta qualquer .mp4 no PC com:");
            draw_text(font, 40.0, 212.0, YELLOW, "rps2 cook-video video.mp4 -o video.ps2vid");
        } else {
            let max_vis = 9usize;
            let start = cursor.saturating_sub(max_vis - 1);
            let end = (start + max_vis).min(entry_count);
            for (row, i) in (start..end).enumerate() {
                let y = 60.0 + row as f32 * 25.0;
                let sel = i == cursor;
                if sel {
                    draw_panel(20.0, y - 2.0, w - 40.0, 22.0, rgb(24, 48, 90), CYAN);
                }
                let item = &entries[i];
                let tag_col = if item.kind.is_audio() { GREEN } else { CYAN };
                draw_fmt(font, 28.0, y + 1.0, tag_col, format_args!("[{}]", item.kind.tag()));
                draw_text(font, 76.0, y + 1.0, if sel { YELLOW } else { WHITE }, item.name.as_str());
            }
        }

        // Now playing audio bar
        draw_panel(12.0, 302.0, w - 24.0, 88.0, rgb(12, 22, 42), rgb(64, 128, 196));
        if !active_audio_name.is_empty() {
            let pos = Music::position_secs();
            let dur = Music::duration_secs();
            let ratio = if dur > 0.01 { (pos / dur).clamp(0.0, 1.0) } else { 0.0 };
            let p_str = fmt_time_mmss(pos);
            let d_str = fmt_time_mmss(dur);
            draw_fmt(
                font,
                24.0,
                312.0,
                GREEN,
                format_args!(
                    "{}: {}",
                    if Music::is_playing() { "Tocando" } else { "Pausado" },
                    active_audio_name.as_str()
                ),
            );
            draw_fmt(font, w - 130.0, 312.0, WHITE, format_args!("{} / {}", p_str.as_str(), d_str.as_str()));
            draw_progress_bar(24.0, 340.0, w - 48.0, 12.0, ratio, rgb(20, 32, 56), CYAN);
            draw_text(font, 24.0, 362.0, GRAY, "[Tri] Pausar/Continuar  [L1/R1] -5s/+5s  [O] Parar  [Select] Mudo");
        } else {
            draw_text(font, 24.0, 326.0, GRAY, status.as_str());
        }

        draw_panel(12.0, h - 46.0, w - 24.0, 34.0, rgb(14, 24, 48), CYAN);
        draw_text(font, 24.0, h - 36.0, YELLOW, "[X] Abrir   [Sq] Atualizar   [L2/R2] Volume   [Select] Mudo");
    }
}
