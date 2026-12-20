#![no_std]
#![no_main]

//! PS2 Cube Jumper — Plataforma 3D 480p com texturas PSMT8, Fog GS, iluminacao per-vertex e save MC0/MC1.

mod assets;
mod audio;
mod hud;
mod levels;
mod lighting;
mod math;
mod menus;
mod models;
mod physics;
mod save;
mod visuals;
mod world;

use ps2::prelude::*;

use crate::audio::SynthAudio;
use crate::levels::{LEVELS, LEVEL_COUNT};
use crate::math::shape_stick;
use crate::menus::{
    draw_title, AppMode, PauseMenu, PauseScreen, TitleMenu, TitleScreen, UiView, PAUSE_MENU_ITEMS,
    TITLE_MENU_ITEMS,
};
use crate::physics::PlayerInput;
use crate::save::{SaveData, SavePrefs};
use crate::visuals::{draw_sky_backdrop, SparkFx};
use crate::world::World;

fn current_prefs(world: &World, audio: &SynthAudio) -> SavePrefs {
    SavePrefs {
        muted: audio.muted,
        cam_sens_idx: world.cam_sens_idx,
        fog_enabled: world.lighting.fog_enabled,
        invert_cam_x: world.invert_cam_x,
    }
}

/// Processa entradas na Tela de Titulo. Retorna `true` ao iniciar uma fase.
fn handle_title_input(
    p: PadHandle,
    world: &mut World,
    title: &mut TitleMenu,
    audio: &mut SynthAudio,
    save: &mut SaveData,
) -> bool {
    let up = p.nav_just_pressed(Btn::Up);
    let dn = p.nav_just_pressed(Btn::Down);
    let ok = p.just_pressed(Btn::Cross);
    let start = p.just_pressed(Btn::Start);
    let back = p.just_pressed(Btn::Circle);

    if p.just_pressed(Btn::Triangle) {
        audio.set_muted(!audio.muted);
        audio.play_menu_move();
        let _ = save.save_prefs(current_prefs(world, audio));
    }

    match title.screen {
        TitleScreen::Main => {
            if up {
                title.cursor = (title.cursor + TITLE_MENU_ITEMS - 1) % TITLE_MENU_ITEMS;
                audio.play_menu_move();
            } else if dn {
                title.cursor = (title.cursor + 1) % TITLE_MENU_ITEMS;
                audio.play_menu_move();
            }

            if start {
                world.load_level(title.level_cursor);
                audio.play_menu_select();
                return true;
            }

            if ok {
                match title.cursor {
                    0 => {
                        world.load_level(title.level_cursor);
                        audio.play_menu_select();
                        return true;
                    }
                    1 => {
                        title.level_cursor = world.level_idx;
                        title.screen = TitleScreen::Levels;
                        audio.play_menu_select();
                    }
                    2 => {
                        title.screen = TitleScreen::Controls;
                        audio.play_menu_select();
                    }
                    _ => {}
                }
            }
        }
        TitleScreen::Levels => {
            if up {
                title.level_cursor = (title.level_cursor + LEVEL_COUNT - 1) % LEVEL_COUNT;
                let saved_yaw = world.cam_yaw;
                world.load_level(title.level_cursor);
                world.cam_yaw = saved_yaw;
                audio.play_menu_move();
            } else if dn {
                title.level_cursor = (title.level_cursor + 1) % LEVEL_COUNT;
                let saved_yaw = world.cam_yaw;
                world.load_level(title.level_cursor);
                world.cam_yaw = saved_yaw;
                audio.play_menu_move();
            } else if ok || start {
                world.load_level(title.level_cursor);
                audio.play_menu_select();
                return true;
            } else if back {
                title.screen = TitleScreen::Main;
                audio.play_menu_back();
            }
        }
        TitleScreen::Controls => {
            if ok || back || start {
                title.screen = TitleScreen::Main;
                audio.play_menu_back();
            }
        }
    }
    false
}

/// Processa entradas no Menu de Pausa. Retorna `true` para voltar a Tela de Titulo.
fn handle_pause_menu(
    p: PadHandle,
    world: &mut World,
    menu: &mut PauseMenu,
    audio: &mut SynthAudio,
    save: &mut SaveData,
) -> bool {
    let up = p.nav_just_pressed(Btn::Up);
    let dn = p.nav_just_pressed(Btn::Down);
    let lt = p.nav_just_pressed(Btn::Left);
    let rt = p.nav_just_pressed(Btn::Right);
    let ok = p.just_pressed(Btn::Cross);
    let back = p.just_pressed(Btn::Circle);
    let tri = p.just_pressed(Btn::Triangle);

    match menu.screen {
        PauseScreen::Main => {
            if up {
                menu.main_cursor = (menu.main_cursor + PAUSE_MENU_ITEMS - 1) % PAUSE_MENU_ITEMS;
                audio.play_menu_move();
            } else if dn {
                menu.main_cursor = (menu.main_cursor + 1) % PAUSE_MENU_ITEMS;
                audio.play_menu_move();
            }

            if back {
                world.paused = false;
                audio.play_menu_back();
                return false;
            }

            let mut prefs_changed = false;
            match menu.main_cursor {
                0 if ok => {
                    world.paused = false;
                    audio.play_menu_select();
                }
                1 if ok => {
                    world.load_level(world.level_idx);
                    audio.play_menu_select();
                }
                2 if ok || rt => {
                    menu.level_cursor = world.level_idx;
                    menu.screen = PauseScreen::Levels;
                    audio.play_menu_select();
                }
                3 if ok || lt || rt => {
                    let next = !world.lighting.fog_enabled;
                    world.lighting.set_fog_enabled(next);
                    audio.play_menu_move();
                    prefs_changed = true;
                }
                4 if ok || lt || rt => {
                    audio.set_muted(!audio.muted);
                    audio.play_menu_move();
                    prefs_changed = true;
                }
                5 if ok || rt => {
                    world.cam_sens_idx = (world.cam_sens_idx + 1) % 3;
                    audio.play_menu_move();
                    prefs_changed = true;
                }
                5 if lt => {
                    world.cam_sens_idx = (world.cam_sens_idx + 2) % 3;
                    audio.play_menu_move();
                    prefs_changed = true;
                }
                5 if tri => {
                    world.invert_cam_x = !world.invert_cam_x;
                    audio.play_menu_move();
                    prefs_changed = true;
                }
                6 if ok => {
                    if save.save_prefs(current_prefs(world, audio)) {
                        audio.play_save_ok();
                    } else {
                        audio.play_menu_back();
                    }
                }
                7 if ok || rt => {
                    menu.screen = PauseScreen::Controls;
                    audio.play_menu_select();
                }
                8 if ok => {
                    world.paused = false;
                    audio.play_menu_back();
                    return true;
                }
                _ => {}
            }
            if prefs_changed {
                let _ = save.save_prefs(current_prefs(world, audio));
            }
        }
        PauseScreen::Levels => {
            if up {
                menu.level_cursor = (menu.level_cursor + LEVEL_COUNT - 1) % LEVEL_COUNT;
                audio.play_menu_move();
            } else if dn {
                menu.level_cursor = (menu.level_cursor + 1) % LEVEL_COUNT;
                audio.play_menu_move();
            } else if ok {
                world.load_level(menu.level_cursor);
                audio.play_menu_select();
            } else if back {
                menu.screen = PauseScreen::Main;
                audio.play_menu_back();
            }
        }
        PauseScreen::Controls => {
            if ok || back {
                menu.screen = PauseScreen::Main;
                audio.play_menu_back();
            }
        }
    }
    false
}

#[ps2::main(resolution = "640x448p", boot_logo = false, audio = true, debug_toggle = "l3")]
fn main() {
    let mut save = SaveData::load_or_default();
    let mut audio = SynthAudio::init(save.prefs.muted);

    let mut world = World::init(
        save.prefs.fog_enabled,
        save.prefs.cam_sens_idx,
        save.prefs.invert_cam_x,
    );
    let mut mode = AppMode::Title;
    let mut title_menu = TitleMenu::new();
    let mut pause_menu = PauseMenu::new();
    let mut sparks = SparkFx::new(0x4355_4245);
    let mut title_spark_timer = 0.0f32;
    let mut dash_trail_timer = 0.0f32;

    while next_frame() {
        let delta = dt().clamp(0.001, 0.04);
        let t = elapsed_secs();
        let (sw_u, sh_u) = screen_size();
        let sw = sw_u as f32;
        let sh = sh_u as f32;

        save.tick_toast(delta);
        let p = pad(0);

        if mode == AppMode::Title {
            if handle_title_input(p, &mut world, &mut title_menu, &mut audio, &mut save) {
                mode = AppMode::Playing;
            } else {
                world.step_title(delta, t);
                title_spark_timer -= delta;
                if title_spark_timer <= 0.0 {
                    title_spark_timer = 0.34;
                    if let Some(xy) = project_to_screen(world.player.pos) {
                        sparks.burst(xy, 3, CYAN, 3.8);
                    }
                }
            }
        } else {
            if p.just_pressed(Btn::Start) {
                if world.paused {
                    world.paused = false;
                    audio.play_menu_back();
                } else {
                    world.paused = true;
                    pause_menu.open(world.level_idx);
                    audio.play_menu_select();
                }
            } else if world.paused {
                if handle_pause_menu(p, &mut world, &mut pause_menu, &mut audio, &mut save) {
                    let _ = save.record_crystals(world.level_idx, world.crystals_got);
                    title_menu.reset(world.level_idx);
                    world.load_level(world.level_idx);
                    mode = AppMode::Title;
                }
            } else if p.just_pressed(Btn::Select) {
                world.load_level(world.level_idx);
                audio.play_menu_select();
            } else if world.won && p.just_pressed(Btn::Cross) {
                let next = (world.level_idx + 1) % LEVEL_COUNT;
                world.load_level(next);
                audio.play_checkpoint();
            }

            if mode == AppMode::Playing {
                let lstick = p.left_stick_radial();
                let rstick = p.right_stick_radial();

                let dpad_x = p.axis_buttons(Btn::Left, Btn::Right);
                let dpad_y = p.axis_buttons(Btn::Down, Btn::Up);
                let move_x = (shape_stick(lstick[0]) + dpad_x).clamp(-1.0, 1.0);
                let move_y = (shape_stick(-lstick[1]) + dpad_y).clamp(-1.0, 1.0);

                let cam_orbit = rstick[0] + p.axis_buttons(Btn::L1, Btn::R1);
                let cam_zoom = p.axis_buttons(Btn::R2, Btn::L2);

                let input = PlayerInput {
                    move_x,
                    move_y,
                    jump_pressed: !world.won && !world.paused && p.just_pressed(Btn::Cross),
                    jump_held: !world.paused && p.down(Btn::Cross),
                    dash_pressed: !world.won && !world.paused && p.just_pressed(Btn::Square),
                    cam_orbit,
                    cam_pitch_in: rstick[1],
                    cam_zoom,
                    cam_reset: !world.paused
                        && (p.just_pressed(Btn::Circle) || p.just_pressed(Btn::R3)),
                };

                let fb = world.step(delta, t, input);
                let player_xy = project_to_screen(world.player.pos);

                if fb.jumped {
                    audio.play_jump();
                    if let Some(xy) = player_xy {
                        sparks.burst(xy, 8, CYAN, 4.0);
                    }
                    p.rumble_pulse(false, 85, 0.04);
                }
                if fb.double_jumped {
                    audio.play_double_jump();
                    if let Some(xy) = player_xy {
                        sparks.burst(xy, 14, WHITE, 4.4);
                    }
                    p.rumble_pulse(true, 145, 0.07);
                }
                if fb.dashed {
                    audio.play_dash();
                    if let Some(xy) = player_xy {
                        sparks.burst(xy, 12, YELLOW, 4.6);
                    }
                    p.rumble_pulse(false, 130, 0.06);
                }
                if fb.dash_trail {
                    dash_trail_timer -= delta;
                    if dash_trail_timer <= 0.0 {
                        dash_trail_timer = 0.032;
                        if let Some(xy) = player_xy {
                            sparks.burst(xy, 3, rgb(255, 224, 118), 3.4);
                        }
                    }
                }
                if fb.bounced {
                    audio.play_bounce();
                    if let Some(xy) = player_xy {
                        sparks.burst(xy, 18, GREEN, 4.8);
                    }
                    p.rumble_pulse(true, 210, 0.14);
                }
                if fb.landed_speed > 5.0 {
                    audio.play_land(fb.landed_speed);
                    if let Some(xy) = player_xy {
                        sparks.burst([xy[0], xy[1] + 10.0], 8, rgb(160, 224, 255), 3.6);
                    }
                    let power = (fb.landed_speed * 9.5).clamp(65.0, 185.0) as u8;
                    p.rumble_pulse(false, power, 0.055);
                }
                if let Some(bpos) = fb.crumbled_pos {
                    audio.play_crumble();
                    if let Some(bxy) = project_to_screen(bpos) {
                        sparks.burst(bxy, 14, ORANGE, 4.4);
                    }
                }
                if let Some(cpos) = fb.collected_pos {
                    audio.play_crystal_combo(fb.collected_combo);
                    if let Some(cxy) = project_to_screen(cpos) {
                        sparks.burst(cxy, 16, CYAN, 4.4);
                    }
                    p.rumble_pulse(false, 140, 0.08);
                }
                if fb.checkpoint_reached {
                    audio.play_checkpoint();
                    if let Some(xy) = player_xy {
                        sparks.burst(xy, 18, YELLOW, 4.6);
                    }
                    p.rumble_pulse(true, 190, 0.14);
                }
                if fb.fell {
                    audio.play_fall();
                    p.rumble_pulse(true, 200, 0.18);
                }
                if fb.won_now {
                    audio.play_win();
                    let (improved, medal) =
                        save.record_clear(world.level_idx, world.elapsed, world.crystals_got);
                    world.new_record = improved;
                    world.earned_medal = medal;
                    if let Some(xy) = player_xy {
                        sparks.burst(xy, 24, YELLOW, 5.0);
                    }
                    p.rumble_pulse(true, 235, 0.26);
                }
            }
        }

        sparks.update(delta);
        audio.sync_state(mode == AppMode::Playing && world.paused, world.level_idx);

        let lcfg = LEVELS[world.level_idx].lighting;
        draw_sky_backdrop(lcfg, world.cam_yaw, world.cam_pitch, t, sw, sh);

        draw_scene();
        sparks.draw();

        let view = UiView {
            sw,
            sh,
            t,
            audio_ready: audio.ready,
            audio_muted: audio.muted,
        };
        if mode == AppMode::Title {
            draw_title(&world, &title_menu, &save, view);
            hud::draw_save_toast(&save, sw, sh);
        } else {
            hud::draw_hud(&world, &pause_menu, &save, view);
        }
    }
}
