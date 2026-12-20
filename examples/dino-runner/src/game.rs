//! Faithful Chromium `offline.js` T-Rex Runner state machine, physics, and Title Menu controller.

use ps2::prelude::*;

pub use crate::game_types::{
    Cloud, DustPuff, FrameEvents, GamePhase, InputFrame, MenuScreen, NightStar, Obstacle,
    ObstacleKind, ThemeMode, DINO_X, GROUND_Y,
};
use crate::game_types::{
    ACCELERATION, BASE_SPEED, CLEAR_TIME_SECS, DINO_GROUND_Y, DROP_VELOCITY, GRAVITY,
    INITIAL_JUMP_VEL, INVERT_DISTANCE, MAIN_MENU_COUNT, MAX_SPEED, MIN_JUMP_HEIGHT,
    NIGHT_DURATION_SECS, SCORE_COEFF, SETTINGS_MENU_COUNT, SPEED_DROP_COEFF,
};
use crate::hitbox::check_dino_collision;
use crate::save::{DinoSaveData, StorageStatus};

pub struct DinoGame {
    pub phase: GamePhase,
    pub theme_mode: ThemeMode,
    pub muted: bool,
    pub storage_status: StorageStatus,
    pub menu_screen: MenuScreen,
    pub menu_cursor: usize,
    pub settings_cursor: usize,
    pub menu_fade: f32,
    pub menu_t: f32,

    pub dino_y: f32,
    pub dino_vy: f32,
    pub ducking: bool,
    pub speed_drop: bool,
    pub on_ground: bool,
    pub reached_min_height: bool,

    pub speed: f32,
    pub distance_px: f32,
    pub score: u32,
    pub high_score: u32,
    pub total_runs: u32,
    pub new_record: bool,

    pub run_anim_t: f32,
    pub world_dist: f32,
    pub night_blend: f32,
    pub night_active: bool,
    pub night_timer: f32,
    pub next_invert_score: u32,
    pub moon_x: f32,
    pub moon_phase: usize,

    pub milestone_score: u32,
    pub milestone_flash: f32,
    pub shake_timer: f32,
    pub gameover_lock: f32,
    pub blink_timer: f32,
    pub blink_count: u8,

    run_start_hi: u32,
    clear_timer: f32,
    jump_buffer: f32,
    coyote_timer: f32,
    pub(crate) spawn_gap: f32,
    step_dust_timer: f32,
    last_milestone: u32,
    pub(crate) recent_kinds: [Option<ObstacleKind>; 2],

    pub rng: Rng32,
    pub obstacles: [Obstacle; 6],
    pub dust: [DustPuff; 20],
    pub clouds: [Cloud; 4],
    pub stars: [NightStar; 5],
}

impl DinoGame {
    pub fn from_save(save: DinoSaveData, storage_status: StorageStatus) -> Self {
        let theme = ThemeMode::from_u8(save.theme_mode);
        let initial_night = if theme == ThemeMode::Night { 1.0 } else { 0.0 };
        Self {
            phase: GamePhase::TitleMenu,
            theme_mode: theme,
            muted: save.muted,
            storage_status,
            menu_screen: MenuScreen::Main,
            menu_cursor: 0,
            settings_cursor: 0,
            menu_fade: 1.0,
            menu_t: 0.0,

            dino_y: DINO_GROUND_Y,
            dino_vy: 0.0,
            ducking: false,
            speed_drop: false,
            on_ground: true,
            reached_min_height: false,

            speed: BASE_SPEED,
            distance_px: 0.0,
            score: 0,
            high_score: save.high_score,
            total_runs: save.total_runs,
            new_record: false,

            run_anim_t: 0.0,
            world_dist: 0.0,
            night_blend: initial_night,
            night_active: theme == ThemeMode::Night,
            night_timer: 0.0,
            next_invert_score: INVERT_DISTANCE,
            moon_x: 520.0,
            moon_phase: 1,

            milestone_score: 0,
            milestone_flash: 0.0,
            shake_timer: 0.0,
            gameover_lock: 0.0,
            blink_timer: 2.0,
            blink_count: 0,

            run_start_hi: save.high_score,
            clear_timer: CLEAR_TIME_SECS,
            jump_buffer: 0.0,
            coyote_timer: 0.0,
            spawn_gap: 240.0,
            step_dust_timer: 0.0,
            last_milestone: 0,
            recent_kinds: [None, None],

            rng: Rng32::new(0xD1A0_5900 ^ save.high_score.wrapping_mul(2654435761)),
            obstacles: [Obstacle::empty(); 6],
            dust: [DustPuff::empty(); 20],
            clouds: [
                Cloud { x: 140.0, y: 84.0, speed_mul: 0.14 },
                Cloud { x: 325.0, y: 122.0, speed_mul: 0.10 },
                Cloud { x: 485.0, y: 74.0, speed_mul: 0.16 },
                Cloud { x: 620.0, y: 108.0, speed_mul: 0.12 },
            ],
            stars: [
                NightStar { x: 112.0, y: 76.0, variant: 0 },
                NightStar { x: 248.0, y: 108.0, variant: 1 },
                NightStar { x: 372.0, y: 68.0, variant: 2 },
                NightStar { x: 492.0, y: 126.0, variant: 0 },
                NightStar { x: 586.0, y: 92.0, variant: 1 },
            ],
        }
    }

    pub const fn to_save_data(&self) -> DinoSaveData {
        DinoSaveData {
            high_score: self.high_score,
            total_runs: self.total_runs,
            theme_mode: self.theme_mode.as_u8(),
            muted: self.muted,
        }
    }

    pub fn start_run(&mut self, from_menu: bool, events: &mut FrameEvents) {
        self.obstacles = [Obstacle::empty(); 6];
        self.dust = [DustPuff::empty(); 20];
        self.dino_y = DINO_GROUND_Y;
        self.dino_vy = INITIAL_JUMP_VEL * 0.92;
        self.ducking = false;
        self.speed_drop = false;
        self.on_ground = false;
        self.reached_min_height = false;
        self.speed = BASE_SPEED;
        self.distance_px = 0.0;
        self.score = 0;
        self.run_start_hi = self.high_score;
        self.new_record = false;
        self.total_runs = self.total_runs.saturating_add(1);
        self.milestone_score = 0;
        self.milestone_flash = 0.0;
        self.last_milestone = 0;
        self.clear_timer = CLEAR_TIME_SECS;
        self.jump_buffer = 0.0;
        self.coyote_timer = 0.0;
        self.spawn_gap = 260.0;
        self.recent_kinds = [None, None];
        self.next_invert_score = INVERT_DISTANCE;
        self.night_active = self.theme_mode == ThemeMode::Night;
        self.night_timer = 0.0;
        self.menu_screen = MenuScreen::Main;
        self.spawn_dust(DINO_X + 14.0, GROUND_Y - 2.0, 6, 1.0);
        events.jumped = true;

        if from_menu {
            self.phase = GamePhase::Intro;
            self.menu_fade = 1.0;
        } else {
            self.phase = GamePhase::Playing;
            self.menu_fade = 0.0;
        }
    }

    pub fn return_to_menu(&mut self) {
        self.phase = GamePhase::TitleMenu;
        self.obstacles = [Obstacle::empty(); 6];
        self.dust = [DustPuff::empty(); 20];
        self.dino_y = DINO_GROUND_Y;
        self.dino_vy = 0.0;
        self.ducking = false;
        self.speed_drop = false;
        self.on_ground = true;
        self.menu_fade = 1.0;
        self.menu_screen = MenuScreen::Main;
        self.night_active = self.theme_mode == ThemeMode::Night;
    }

    fn step_dino_physics(&mut self, dt: f32, input: InputFrame, events: &mut FrameEvents) {
        if input.jump_pressed {
            self.jump_buffer = 0.085;
        } else {
            self.jump_buffer = (self.jump_buffer - dt).max(0.0);
        }

        if self.on_ground {
            self.coyote_timer = 0.045;
        } else {
            self.coyote_timer = (self.coyote_timer - dt).max(0.0);
        }

        if self.jump_buffer > 0.0 && self.coyote_timer > 0.0 {
            let speed_bonus = (self.speed / 60.0) * 6.0;
            self.dino_vy = INITIAL_JUMP_VEL - speed_bonus;
            self.on_ground = false;
            self.ducking = false;
            self.speed_drop = false;
            self.reached_min_height = false;
            self.jump_buffer = 0.0;
            self.coyote_timer = 0.0;
            self.spawn_dust(DINO_X + 14.0, GROUND_Y - 2.0, 5, 0.95);
            events.jumped = true;
        }

        if !self.on_ground {
            if DINO_GROUND_Y - self.dino_y >= MIN_JUMP_HEIGHT {
                self.reached_min_height = true;
            }
            if input.jump_released && self.reached_min_height && self.dino_vy < DROP_VELOCITY {
                self.dino_vy = DROP_VELOCITY;
            }
            if input.duck_held {
                self.speed_drop = true;
            }
            let g = if self.speed_drop { GRAVITY * SPEED_DROP_COEFF } else { GRAVITY };
            self.dino_vy += g * dt;
            self.dino_y += self.dino_vy * dt;

            if self.dino_y >= DINO_GROUND_Y {
                let impact = self.dino_vy;
                self.dino_y = DINO_GROUND_Y;
                self.dino_vy = 0.0;
                self.on_ground = true;
                self.ducking = input.duck_held;
                self.speed_drop = false;
                if impact > 300.0 {
                    self.spawn_dust(DINO_X + 18.0, GROUND_Y - 2.0, 6, 1.15);
                }
            }
        } else {
            self.dino_y = DINO_GROUND_Y;
            self.ducking = input.duck_held;
            self.step_dust_timer -= dt;
            if self.step_dust_timer <= 0.0 {
                self.spawn_dust(DINO_X + 8.0, GROUND_Y - 1.0, 1, 0.5);
                self.step_dust_timer = if self.ducking { 0.085 } else { 0.125 };
            }
        }
    }

    fn update_title_menu(&mut self, dt: f32, screen_w: f32, input: InputFrame, events: &mut FrameEvents) {
        self.menu_t += dt;
        self.blink_timer -= dt;
        if self.blink_timer <= -0.14 {
            self.blink_count = self.blink_count.wrapping_add(1);
            self.blink_timer = if self.blink_count % 3 == 0 {
                3.4 + self.rng.next_f32() * 1.4
            } else {
                1.6 + self.rng.next_f32() * 1.6
            };
        }
        self.step_clouds(dt, screen_w, 115.0);
        self.step_night_blend(dt, screen_w);

        match self.menu_screen {
            MenuScreen::Main => {
                if input.nav_up {
                    self.menu_cursor = (self.menu_cursor + MAIN_MENU_COUNT - 1) % MAIN_MENU_COUNT;
                    events.menu_move = true;
                } else if input.nav_down {
                    self.menu_cursor = (self.menu_cursor + 1) % MAIN_MENU_COUNT;
                    events.menu_move = true;
                }
                if input.confirm_pressed || input.pause_pressed {
                    match self.menu_cursor {
                        0 => self.start_run(true, events),
                        1 => {
                            self.menu_screen = MenuScreen::Settings;
                            self.settings_cursor = 0;
                            events.menu_confirm = true;
                        }
                        _ => {
                            events.menu_confirm = true;
                            events.exit_requested = true;
                        }
                    }
                }
            }
            MenuScreen::Settings => {
                if input.back_pressed {
                    self.menu_screen = MenuScreen::Main;
                    events.menu_move = true;
                    return;
                }
                if input.nav_up {
                    self.settings_cursor =
                        (self.settings_cursor + SETTINGS_MENU_COUNT - 1) % SETTINGS_MENU_COUNT;
                    events.menu_move = true;
                } else if input.nav_down {
                    self.settings_cursor = (self.settings_cursor + 1) % SETTINGS_MENU_COUNT;
                    events.menu_move = true;
                }
                if input.nav_left || input.nav_right {
                    if self.settings_cursor == 0 {
                        self.theme_mode = self.theme_mode.next();
                        self.night_active = self.theme_mode == ThemeMode::Night;
                        events.menu_move = true;
                        events.save_dirty = true;
                    } else if self.settings_cursor == 1 {
                        self.muted = !self.muted;
                        events.menu_move = true;
                        events.save_dirty = true;
                    }
                }
                if input.confirm_pressed || input.pause_pressed {
                    match self.settings_cursor {
                        0 => {
                            self.theme_mode = self.theme_mode.next();
                            self.night_active = self.theme_mode == ThemeMode::Night;
                            events.menu_confirm = true;
                            events.save_dirty = true;
                        }
                        1 => {
                            self.muted = !self.muted;
                            events.menu_confirm = true;
                            events.save_dirty = true;
                        }
                        2 => {
                            self.menu_screen = MenuScreen::Controls;
                            events.menu_confirm = true;
                        }
                        _ => {
                            self.menu_screen = MenuScreen::Main;
                            events.menu_confirm = true;
                        }
                    }
                }
            }
            MenuScreen::Controls => {
                if input.back_pressed || input.confirm_pressed || input.pause_pressed {
                    self.menu_screen = MenuScreen::Settings;
                    events.menu_confirm = true;
                }
            }
        }
    }

    pub fn update(&mut self, dt: f32, screen_w: f32, input: InputFrame) -> FrameEvents {
        let dt = dt.clamp(0.0, 0.05);
        let mut events = FrameEvents::default();

        if self.shake_timer > 0.0 {
            self.shake_timer = (self.shake_timer - dt).max(0.0);
        }
        self.step_dust(dt);

        match self.phase {
            GamePhase::TitleMenu => {
                self.update_title_menu(dt, screen_w, input, &mut events);
                return events;
            }
            GamePhase::Intro => {
                self.menu_fade = (self.menu_fade - dt * 3.0).max(0.0);
                self.world_dist += self.speed * 0.65 * dt;
                self.step_clouds(dt, screen_w, self.speed * 0.65);
                self.step_night_blend(dt, screen_w);
                self.step_dino_physics(dt, InputFrame::default(), &mut events);
                if self.on_ground && self.menu_fade <= 0.01 {
                    self.menu_fade = 0.0;
                    self.phase = GamePhase::Playing;
                }
                return events;
            }
            GamePhase::Paused => {
                if input.pause_pressed || input.confirm_pressed {
                    self.phase = GamePhase::Playing;
                    events.menu_confirm = true;
                } else if input.back_pressed {
                    self.return_to_menu();
                    events.menu_move = true;
                }
                return events;
            }
            GamePhase::GameOver => {
                self.gameover_lock = (self.gameover_lock - dt).max(0.0);
                self.step_night_blend(dt, screen_w);
                if self.gameover_lock <= 0.0 {
                    if input.jump_pressed || input.confirm_pressed {
                        self.start_run(false, &mut events);
                    } else if input.back_pressed {
                        self.return_to_menu();
                        events.menu_move = true;
                    }
                }
                return events;
            }
            GamePhase::Playing => {
                if input.pause_pressed {
                    self.phase = GamePhase::Paused;
                    events.menu_move = true;
                    return events;
                }
            }
        }

        // Core Chromium run progression
        self.speed = (self.speed + ACCELERATION * dt).min(MAX_SPEED);
        let dx = self.speed * dt;
        self.world_dist += dx;
        self.distance_px += dx;
        self.run_anim_t += dt * (9.5 + (self.speed - BASE_SPEED) * 0.014);

        self.score = ((self.distance_px * SCORE_COEFF) as u32).min(99_999);
        if self.score > self.high_score {
            self.high_score = self.score;
        }

        let bucket = self.score / 100;
        if bucket > self.last_milestone && self.score >= 100 {
            self.last_milestone = bucket;
            self.milestone_score = bucket * 100;
            self.milestone_flash = 1.6;
            events.milestone = true;
        }
        if self.milestone_flash > 0.0 {
            self.milestone_flash = (self.milestone_flash - dt).max(0.0);
        }

        if self.theme_mode == ThemeMode::Auto {
            if !self.night_active && self.score >= self.next_invert_score {
                self.night_active = true;
                self.night_timer = NIGHT_DURATION_SECS;
                self.next_invert_score += INVERT_DISTANCE;
                self.moon_phase = (self.moon_phase + 1) % 7;
                self.moon_x = screen_w - 72.0;
            } else if self.night_active {
                self.night_timer -= dt;
                if self.night_timer <= 0.0 {
                    self.night_active = false;
                }
            }
        }
        self.step_night_blend(dt, screen_w);
        self.step_clouds(dt, screen_w, self.speed);
        self.step_dino_physics(dt, input, &mut events);

        if self.clear_timer > 0.0 {
            self.clear_timer = (self.clear_timer - dt).max(0.0);
        } else {
            self.try_spawn_obstacle(screen_w);
        }

        for obs in &mut self.obstacles {
            if !obs.active {
                continue;
            }
            let obs_speed = (self.speed + obs.speed_offset).max(BASE_SPEED * 0.8);
            obs.x -= obs_speed * dt;
            if obs.kind == ObstacleKind::Pterodactyl {
                obs.wing_timer += dt;
                if obs.wing_timer >= 0.166 {
                    obs.wing_timer -= 0.166;
                    obs.wing_frame ^= 1;
                }
            }
            if obs.x + obs.w < -36.0 {
                obs.active = false;
                continue;
            }
            if check_dino_collision(DINO_X, self.dino_y, self.ducking, obs) {
                self.phase = GamePhase::GameOver;
                self.new_record = self.high_score > self.run_start_hi && self.high_score > 0;
                self.shake_timer = 0.22;
                self.gameover_lock = 0.30;
                self.spawn_dust(DINO_X + 20.0, self.dino_y + 20.0, 10, 1.45);
                events.crashed = true;
                events.save_dirty = true;
                break;
            }
        }

        events
    }

    #[inline]
    pub fn speed_multiplier(&self) -> f32 {
        self.speed / BASE_SPEED
    }
}
