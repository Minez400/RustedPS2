#![no_std]
#![no_main]

mod atlas;
mod audio;
mod game;
mod game_types;
mod game_world;
mod hitbox;
mod render;
mod render_menu;
mod save;

use ps2::prelude::*;
use ps2::screen::Screen;
use ps2::system::System;

use crate::audio::DinoAudio;
use crate::game::{DinoGame, InputFrame};

#[ps2::main(resolution = "640x448", depth = 16, audio = true, debug_toggle = "select")]
fn main() {
    Screen::set_dither(false);

    let atlas = load_image("dino_atlas.png");
    let (saved, storage_status) = save::load_save();
    let mut game = DinoGame::from_save(saved, storage_status);
    let mut audio = DinoAudio::new();
    audio.set_muted(game.muted);

    let mut prev_analog_up = false;

    while next_frame() {
        let dt = dt();
        let p = pad(0);
        let move_vec = p.move_2d();
        let analog_up = move_vec[1] < -0.5;
        let analog_up_released = prev_analog_up && !analog_up;
        prev_analog_up = analog_up;

        let input = InputFrame {
            jump_pressed: p.just_pressed(Btn::Cross) || p.nav_just_pressed(Btn::Up),
            jump_released: p.just_released(Btn::Cross)
                || p.just_released(Btn::Up)
                || analog_up_released,
            duck_held: p.any_down(&[Btn::Down, Btn::R2]) || move_vec[1] > 0.5,
            pause_pressed: p.just_pressed(Btn::Start),
            back_pressed: p.any_pressed(&[Btn::Circle, Btn::Triangle]),
            nav_up: p.nav_just_pressed(Btn::Up),
            nav_down: p.nav_just_pressed(Btn::Down),
            nav_left: p.nav_just_pressed(Btn::Left),
            nav_right: p.nav_just_pressed(Btn::Right),
            confirm_pressed: p.just_pressed(Btn::Cross),
        };

        let (sw, sh) = screen_size();
        let events = game.update(dt, sw as f32, input);

        audio.set_muted(game.muted);
        audio.tick(dt);
        if events.jumped {
            audio.play_jump();
        }
        if events.milestone {
            audio.play_milestone();
        }
        if events.crashed {
            audio.play_crash();
            p.rumble_pulse(true, 210, 0.22);
        }
        if events.menu_move {
            audio.play_menu_move();
        }
        if events.menu_confirm {
            audio.play_menu_confirm();
        }
        if events.save_dirty {
            if let Some(status) = save::write_save(game.to_save_data()) {
                game.storage_status = status;
            }
        }
        if events.exit_requested {
            System::exit_to_browser();
        }

        render::draw_game(&game, atlas, sw, sh);
    }
}
