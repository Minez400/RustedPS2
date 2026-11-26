#![no_std]
#![no_main]

use ps2::prelude::*;
use ps2::raw::io::mc::{decode_save_packet, encode_save_packet, format_mc_save_path, SaveSlotHeader};

#[ps2::main]
fn main() {
    set_clear_color(rgb(12, 20, 34));
    set_camera([0.0, 1.0, 6.0], [0.0, 0.0, 0.0]);
    let hero = spawn_colored_cube([0.0, 0.0, 0.0], 1.0, CYAN);

    // Assets cooked automatically from `assets/` into `target/cooked/data.rpak` by `rps2 build`
    let badge = load_image("badge.png");
    let chime = load_sound("chime.wav");

    let mut path_buf = [0u8; 48];
    let save_path = format_mc_save_path(0, "RUST00100", "SAVE.DAT", &mut path_buf)
        .unwrap_or("mc0:/SAVE.DAT");

    let mut save_gen = 1u32;
    let mut score = 100u32;
    let mut save_buf = [0u8; 64];

    let refresh_save = |gen: u32, pts: u32, buf: &mut [u8; 64]| -> (u32, bool) {
        let mut payload = [0u8; 8];
        payload[0..4].copy_from_slice(&pts.to_le_bytes());
        payload[4..8].copy_from_slice(&(gen * 10).to_le_bytes());
        if let Ok(pkt) = encode_save_packet(gen, &payload, buf) {
            if let Ok(hdr) = SaveSlotHeader::from_le_bytes(pkt) {
                if let Ok((dec_gen, dec_pay)) = decode_save_packet(pkt) {
                    let ok = dec_gen == gen && dec_pay == payload;
                    return (hdr.checksum, ok);
                }
            }
        }
        (0, false)
    };

    let (mut verified_crc, mut verified_ok) = refresh_save(save_gen, score, &mut save_buf);

    let mut res_320 = false;
    let mut bit16 = false;
    let mut t = 0.0f32;

    while next_frame() {
        let step = dt();
        t += step;
        rotate(hero, 0.5 * step, 0.9 * step, 0.0);

        if pad(0).just_pressed(Btn::Cross) {
            play_sound(chime);
        }
        if pad(0).just_pressed(Btn::Square) {
            save_gen += 1;
            score += 250;
            let (c, ok) = refresh_save(save_gen, score, &mut save_buf);
            verified_crc = c;
            verified_ok = ok;
            play_sound(chime);
        }
        if pad(0).just_pressed(Btn::Select) {
            res_320 = !res_320;
            let _ = set_resolution(if res_320 {
                Res::Ntsc320x224
            } else {
                Res::Ntsc640x448
            });
        }
        if pad(0).just_pressed(Btn::Start) {
            bit16 = !bit16;
            let _ = set_16bit_color(bit16);
        }

        draw_scene();

        let (sw, _sh) = screen_size();
        let w = sw as f32;

        // Draw auto-cooked badge.png as 9-slice frame, 1:1 sprite, and pulsing zoomed sprite
        draw_nine_slice(badge, 16.0, 14.0, w - 32.0, 92.0, 6.0);
        text_shadow!(32.0, 26.0, WHITE, "ASSETS (.RPAK) + MEMORY CARD + RESOLUÇÃO");
        text!(32.0, 46.0, CYAN, "[X] Tocar chime.wav  [Quadrado] Gravar Save CRC");
        text!(
            32.0,
            64.0,
            YELLOW,
            "[Select] {}  [Start] {}",
            resolution_name(),
            if bit16 { "16-bit VRAM" } else { "32-bit VRAM" }
        );
        text!(
            32.0,
            82.0,
            if verified_ok { GREEN } else { RED },
            "{} | Gen #{} Pts {} CRC 0x{:08X}",
            save_path,
            save_gen,
            score,
            verified_crc
        );

        let pulse = 1.5 + 0.5 * sin(t * 3.0);
        draw_image(badge, 24.0, 122.0);
        draw_sprite_ex(badge, SpriteParams::at(w - 80.0, 122.0).size(32.0 * pulse, 32.0 * pulse));

        show_debug();
    }
}
