use ps2::draw::{DrawBatch, SpriteParams};
use ps2::prelude::*;

/// Standing T-Rex sprites (`44x47` px).
pub const DINO_IDLE: [u16; 4] = [0, 0, 44, 47];
pub const DINO_RUN: [[u16; 4]; 2] = [[48, 0, 92, 47], [96, 0, 140, 47]];
pub const DINO_CRASH: [u16; 4] = [144, 0, 188, 47];
pub const DINO_BLINK: [u16; 4] = [320, 0, 364, 47];

/// Ducking T-Rex sprites (`59x47` frame with crouched body occupying bottom `30px`).
pub const DINO_DUCK: [[u16; 4]; 2] = [[192, 0, 251, 47], [256, 0, 315, 47]];

/// Chrome Game Over circular restart icon (`36x32`).
pub const RESTART_BTN: [u16; 4] = [368, 0, 404, 32];

/// 3 twinkling Chrome pixel-art star shapes (`9x9` each).
pub const STARS: [[u16; 4]; 3] = [
    [412, 0, 421, 9],
    [424, 0, 433, 9],
    [436, 0, 445, 9],
];

/// Chrome desert horizon bump and dip tiles (`64x14`, baseline at local `y = 8`).
pub const HORIZON_BUMP: [u16; 4] = [412, 16, 476, 30];
pub const HORIZON_DIP: [u16; 4] = [412, 32, 476, 46];

/// 3 small cactus variants (`17x35` each).
pub const CACTUS_SMALL: [[u16; 4]; 3] = [
    [0, 64, 17, 99],
    [18, 64, 35, 99],
    [36, 64, 53, 99],
];

/// 3 large cactus variants (`25x47` each).
pub const CACTUS_LARGE: [[u16; 4]; 3] = [
    [56, 64, 81, 111],
    [84, 64, 109, 111],
    [112, 64, 137, 111],
];

/// Pterodactyl wing-flap frames (`46x40` each).
pub const BIRD: [[u16; 4]; 2] = [[144, 64, 190, 104], [192, 64, 238, 104]];

/// Outlined pixel-art Chrome cloud (`46x14`).
pub const CLOUD: [u16; 4] = [240, 64, 286, 78];

/// 7-phase Chrome Night Mode moon (`20x40` crescents, `40x40` full moon at index 3).
pub const MOON_PHASES: [[u16; 4]; 7] = [
    [296, 64, 316, 104],
    [320, 64, 340, 104],
    [344, 64, 364, 104],
    [368, 64, 408, 104],
    [412, 64, 432, 104],
    [436, 64, 456, 104],
    [460, 64, 480, 104],
];

#[inline]
pub fn moon_width(phase: usize) -> f32 {
    if phase == 3 { 40.0 } else { 20.0 }
}

/// Draws a white-ink atlas sprite region inside an active `Draw::batch` lock.
#[inline]
pub fn draw_batched(
    batch: &mut DrawBatch<'_>,
    atlas: TextureHandle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    uv: [u16; 4],
    tint: Rgba32,
) {
    let mut p = SpriteParams::at(x, y).size(w, h);
    p.uv_rect = Some(uv);
    p.tint = tint;
    batch.sprite_ex(atlas, p);
}
