//! Shared state types and authentic Chromium `offline.js` physics constants for Dino Runner.

pub const GROUND_Y: f32 = 342.0;
pub const DINO_X: f32 = 68.0;
pub const DINO_SPRITE_H: f32 = 47.0;
pub const DINO_GROUND_Y: f32 = GROUND_Y - DINO_SPRITE_H;

// Chromium `offline.js` constants converted from 60 Hz pixels/frame to pixels/second.
pub const BASE_SPEED: f32 = 360.0; // 6.0 px/frame * 60
pub const MAX_SPEED: f32 = 780.0; // 13.0 px/frame * 60
pub const ACCELERATION: f32 = 3.6; // 0.001 * 60 * 60 px/s^2
pub const GRAVITY: f32 = 2160.0; // 0.6 * 60 * 60 px/s^2
pub const INITIAL_JUMP_VEL: f32 = -600.0; // -10.0 * 60
pub const MIN_JUMP_HEIGHT: f32 = 30.0;
pub const DROP_VELOCITY: f32 = -300.0; // -5.0 * 60
pub const SPEED_DROP_COEFF: f32 = 3.0;
pub const SCORE_COEFF: f32 = 0.025; // Chromium DistanceMeter.config.COEFFICIENT
pub const INVERT_DISTANCE: u32 = 700;
pub const NIGHT_DURATION_SECS: f32 = 12.0;
pub const CLEAR_TIME_SECS: f32 = 2.2;
pub const MAIN_MENU_COUNT: usize = 3;
pub const SETTINGS_MENU_COUNT: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MenuScreen {
    Main,
    Settings,
    Controls,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GamePhase {
    TitleMenu,
    Intro,
    Playing,
    Paused,
    GameOver,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Auto,
    Day,
    Night,
}

impl ThemeMode {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Day,
            2 => Self::Night,
            _ => Self::Auto,
        }
    }

    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Auto => 0,
            Self::Day => 1,
            Self::Night => 2,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::Day,
            Self::Day => Self::Night,
            Self::Night => Self::Auto,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "AUTO (DIA/NOITE)",
            Self::Day => "DIA CLASSICO",
            Self::Night => "MODO NOTURNO",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ObstacleKind {
    CactusSmall,
    CactusLarge,
    Pterodactyl,
}

#[derive(Clone, Copy)]
pub struct Obstacle {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub kind: ObstacleKind,
    pub count: u8,
    pub variants: [u8; 3],
    pub speed_offset: f32,
    pub wing_timer: f32,
    pub wing_frame: usize,
    pub active: bool,
}

impl Obstacle {
    pub const fn empty() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            kind: ObstacleKind::CactusSmall,
            count: 1,
            variants: [0, 1, 2],
            speed_offset: 0.0,
            wing_timer: 0.0,
            wing_frame: 0,
            active: false,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Cloud {
    pub x: f32,
    pub y: f32,
    pub speed_mul: f32,
}

#[derive(Clone, Copy)]
pub struct NightStar {
    pub x: f32,
    pub y: f32,
    pub variant: usize,
}

#[derive(Clone, Copy)]
pub struct DustPuff {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub max_life: f32,
    pub size: f32,
    pub active: bool,
}

impl DustPuff {
    pub const fn empty() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            life: 0.0,
            max_life: 0.25,
            size: 3.0,
            active: false,
        }
    }
}

#[derive(Default, Clone, Copy)]
pub struct InputFrame {
    pub jump_pressed: bool,
    pub jump_released: bool,
    pub duck_held: bool,
    pub pause_pressed: bool,
    pub back_pressed: bool,
    pub nav_up: bool,
    pub nav_down: bool,
    pub nav_left: bool,
    pub nav_right: bool,
    pub confirm_pressed: bool,
}

#[derive(Default, Clone, Copy)]
pub struct FrameEvents {
    pub jumped: bool,
    pub milestone: bool,
    pub crashed: bool,
    pub menu_move: bool,
    pub menu_confirm: bool,
    pub save_dirty: bool,
    pub exit_requested: bool,
}
