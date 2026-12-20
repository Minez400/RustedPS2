#![no_std]
#![no_main]

//! PS2 Cube Clicker — Cookie Clicker 3D inspirado na animacao do cubo de cristal
//! e nos monolitos da inicializacao do PlayStation 2.

mod audio;
mod format;
mod fx;
mod game;
mod hud;
mod scene3d;

use ps2::prelude::*;

use crate::audio::SynthAudio;
use crate::fx::FxState;
use crate::game::{BonusResult, GameState, THEMES, UPGRADES};
use crate::scene3d::Scene3d;

fn handle_pause_input(
    p: PadHandle,
    game: &mut GameState,
    scene: &mut Scene3d,
    audio: &mut SynthAudio,
    origin: [f32; 2],
    fx: &mut FxState,
    rng: &mut Rng32,
) {
    if p.just_pressed(Btn::L1)
        || p.just_pressed(Btn::R1)
        || p.just_pressed(Btn::Left)
        || p.just_pressed(Btn::Right)
    {
        game.pause_tab = 1 - game.pause_tab;
        game.confirm_rebirth = false;
    }
    if p.just_pressed(Btn::Square) {
        game.theme_idx = (game.theme_idx + 1) % THEMES.len();
    }
    if p.just_pressed(Btn::Triangle) {
        game.audio_muted = !game.audio_muted;
    }
    if p.just_pressed(Btn::Cross) {
        scene.reset_camera();
        game.confirm_rebirth = false;
        game.post_event("Camera orbital restaurada.", 2.5, 1);
    }
    if game.pause_tab == 0 && p.just_pressed(Btn::Circle) {
        if game.pending_rebirth_stars() > 0 {
            if !game.confirm_rebirth {
                game.confirm_rebirth = true;
                audio.play_buy();
            } else {
                let earned = game.rebirth();
                if earned > 0 {
                    audio.play_rebirth();
                    scene.on_evolution();
                    p.rumble_pulse(true, 240, 0.32);
                    fx.spawn_celebration_burst(origin, YELLOW, rng);
                    fx.spawn_banner_popup(origin, "RENASCIMENTO!", YELLOW, rng);
                }
            }
        } else {
            audio.play_denied();
        }
    }
}

fn handle_shop_input(
    p: PadHandle,
    delta: f32,
    nav_repeat: &mut f32,
    game: &mut GameState,
    fx: &mut FxState,
    audio: &mut SynthAudio,
    rng: &mut Rng32,
    cube_xy: [f32; 2],
) {
    if p.just_pressed(Btn::Triangle) || p.just_pressed(Btn::Circle) {
        game.shop_open = false;
        return;
    }

    if p.just_pressed(Btn::Up) {
        game.move_selection(-1);
        *nav_repeat = 0.28;
    } else if p.just_pressed(Btn::Down) {
        game.move_selection(1);
        *nav_repeat = 0.28;
    } else if p.down(Btn::Up) || p.down(Btn::Down) {
        *nav_repeat -= delta;
        if *nav_repeat <= 0.0 {
            if p.down(Btn::Up) {
                game.move_selection(-1);
            } else {
                game.move_selection(1);
            }
            *nav_repeat = 0.10;
        }
    } else {
        *nav_repeat = 0.0;
    }

    if p.just_pressed(Btn::Square) {
        game.buy_bulk = game.buy_bulk.next();
    }

    if p.just_pressed(Btn::Cross) {
        let bought = game.buy_selected();
        if bought > 0 {
            audio.play_buy();
            p.rumble_pulse(false, 145, 0.09);
            fx.spawn_banner_popup(cube_xy, UPGRADES[game.selected].name, GREEN, rng);
        } else {
            audio.play_denied();
            p.rumble_pulse(false, 70, 0.035);
        }
    }
}

fn handle_play_input(
    p: PadHandle,
    game: &mut GameState,
    scene: &mut Scene3d,
    fx: &mut FxState,
    audio: &mut SynthAudio,
    rng: &mut Rng32,
    cube_xy: [f32; 2],
    golden_xy: Option<[f32; 2]>,
) {
    if p.just_pressed(Btn::Triangle) {
        game.cinema_mode = false;
        game.shop_open = true;
        return;
    }

    if p.just_pressed(Btn::Cross) {
        let out = game.register_click(rng);
        scene.on_click(out.is_crit);
        let col = if out.overdrive_ready_now {
            MAGENTA
        } else {
            game.theme().core
        };
        fx.spawn_click_burst(cube_xy, out.gained, out.is_crit, col, rng);
        audio.play_click(out.combo, out.is_crit, rng);
        let vib = if out.is_crit { 200 } else { 115 };
        p.rumble_pulse(out.is_crit, vib, if out.is_crit { 0.11 } else { 0.045 });
    }

    if p.just_pressed(Btn::Square) {
        match game.trigger_bonus() {
            BonusResult::CaughtGolden(burst) => {
                let burst_pos = golden_xy.unwrap_or(cube_xy);
                audio.play_golden();
                p.rumble_pulse(true, 235, 0.25);
                scene.on_click(true);
                fx.spawn_celebration_burst(burst_pos, YELLOW, rng);
                fx.spawn_click_burst(burst_pos, burst, true, YELLOW, rng);
                fx.spawn_banner_popup(burst_pos, "CUBO DOURADO x7!", YELLOW, rng);
            }
            BonusResult::StartedOverdrive => {
                audio.play_golden();
                p.rumble_pulse(true, 215, 0.20);
                scene.on_click(true);
                fx.spawn_celebration_burst(cube_xy, MAGENTA, rng);
                fx.spawn_banner_popup(cube_xy, "SOBRECARGA x3!", MAGENTA, rng);
            }
            BonusResult::NothingReady => {
                audio.play_denied();
            }
        }
    }

    if p.just_pressed(Btn::R3) {
        scene.reset_camera();
    }
}

#[ps2::main(resolution = "640x448", boot_logo = false, audio = true)]
fn main() {
    let mut rng = Rng32::new(0x5053_3243);
    let mut game = GameState::new();
    let mut scene = Scene3d::init();
    let mut fx = FxState::new(&mut rng);
    let mut audio = SynthAudio::init();

    let mut nav_repeat = 0.0f32;
    let mut mote_timer = 0.0f32;
    let mut boot_fade = 1.0f32;

    while next_frame() {
        let delta = dt().clamp(0.001, 0.05);
        let t = elapsed_secs();
        let (sw_u, sh_u) = screen_size();
        let sw = sw_u as f32;
        let sh = sh_u as f32;

        if boot_fade > 0.0 {
            boot_fade = (boot_fade - delta * 1.15).max(0.0);
        }

        let p = pad(0);
        if p.just_pressed(Btn::Start) {
            if game.cinema_mode {
                game.cinema_mode = false;
            } else if game.shop_open {
                game.shop_open = false;
            } else {
                game.paused = !game.paused;
                game.confirm_rebirth = false;
            }
        }
        if !game.paused && !game.shop_open && p.just_pressed(Btn::Select) {
            game.cinema_mode = !game.cinema_mode;
        }

        let cube_xy = scene.project_center(sw, sh);
        let golden_xy = scene.project_golden(&game, sw, sh);
        if game.paused {
            handle_pause_input(p, &mut game, &mut scene, &mut audio, cube_xy, &mut fx, &mut rng);
        } else if game.shop_open {
            handle_shop_input(p, delta, &mut nav_repeat, &mut game, &mut fx, &mut audio, &mut rng, cube_xy);
        } else {
            handle_play_input(p, &mut game, &mut scene, &mut fx, &mut audio, &mut rng, cube_xy, golden_xy);
        }

        let tick_ev = game.tick(delta, &mut rng);
        if tick_ev.golden_spawned {
            audio.play_golden_spawn();
        }
        if tick_ev.evolution_up {
            audio.play_achievement();
            scene.on_evolution();
            p.rumble_pulse(true, 220, 0.22);
            fx.spawn_celebration_burst(cube_xy, CYAN, &mut rng);
            fx.spawn_banner_popup(cube_xy, "EVOLUCAO!", CYAN, &mut rng);
        }
        if tick_ev.new_achievement.is_some() {
            audio.play_achievement();
            fx.spawn_banner_popup(cube_xy, "CONQUISTA +5%!", YELLOW, &mut rng);
        }

        let allow_cam = !game.paused && !game.shop_open;
        let orbit_btn = if allow_cam {
            p.axis_buttons(Btn::L1, Btn::R1)
        } else {
            0.0
        };
        let zoom_btn = if allow_cam {
            p.axis_buttons(Btn::R2, Btn::L2)
        } else {
            0.0
        };
        let rstick = if allow_cam {
            p.right_stick_deadzone(0.18)
        } else {
            [0.0, 0.0]
        };

        let sim_dt = if game.paused { delta * 0.2 } else { delta };
        scene.update(sim_dt, t, &game, rstick, orbit_btn, zoom_btn);

        let cps_now = game.cps();
        if !game.paused && cps_now > 0.1 {
            mote_timer -= delta;
            if mote_timer <= 0.0 {
                fx.spawn_passive_mote(cube_xy, game.theme().accent, &mut rng);
                let rate = if cps_now > 10_000.0 {
                    0.12
                } else if cps_now > 500.0 {
                    0.20
                } else if cps_now > 20.0 {
                    0.34
                } else {
                    0.55
                };
                mote_timer = rate;
            }
        }
        fx.step(delta, sh);

        let energy = ((game.combo_count as f32) / 35.0
            + if game.overdrive_timer > 0.0 { 0.45 } else { 0.0 }
            + if game.golden_bonus_timer > 0.0 { 0.45 } else { 0.0 })
            .clamp(0.0, 1.0);
        audio.step_and_stream(game.audio_muted || game.paused, energy);

        let theme = game.theme();
        set_clear_color(theme.clear);

        let proj = scene.project_center(sw, sh);
        let proj_gold = scene.project_golden(&game, sw, sh);
        fx.draw_backdrop(t, sw, sh, proj, theme, energy);
        draw_scene();
        fx.draw_foreground(t, proj, proj_gold, scene.flash, theme);
        hud::draw_hud(&game, sw, sh, audio.ready);
        fx.draw_boot_fade(boot_fade, sw, sh);
    }
}