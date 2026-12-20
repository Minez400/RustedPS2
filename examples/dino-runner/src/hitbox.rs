//! Exact Chromium `offline.js` multi-box collision detection for T-Rex and obstacles.

use crate::game::{Obstacle, ObstacleKind};

/// Local-space axis-aligned collision box relative to a sprite's top-left corner.
#[derive(Clone, Copy)]
pub struct HitBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl HitBox {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    pub fn overlaps(self, ax: f32, ay: f32, other: Self, bx: f32, by: f32) -> bool {
        let l1 = ax + self.x;
        let t1 = ay + self.y;
        let l2 = bx + other.x;
        let t2 = by + other.y;
        l1 < l2 + other.w && l1 + self.w > l2 && t1 < t2 + other.h && t1 + self.h > t2
    }
}

/// Exact Chromium `Trex.collisionBoxes.RUNNING` (6 tight boxes inside `44x47` sprite).
pub const DINO_RUNNING_BOXES: [HitBox; 6] = [
    HitBox::new(22.0, 0.0, 17.0, 16.0),  // Head / snout
    HitBox::new(1.0, 18.0, 30.0, 9.0),   // Upper torso & tail
    HitBox::new(10.0, 35.0, 14.0, 8.0),  // Legs
    HitBox::new(1.0, 24.0, 29.0, 5.0),   // Mid torso
    HitBox::new(5.0, 30.0, 21.0, 4.0),   // Lower torso
    HitBox::new(9.0, 34.0, 15.0, 4.0),   // Thighs
];

/// Exact Chromium `Trex.collisionBoxes.DUCKING` (inside `59x47` sprite frame).
pub const DINO_DUCKING_BOXES: [HitBox; 1] = [HitBox::new(1.0, 18.0, 55.0, 25.0)];

/// Chromium `CACTUS_SMALL` sub-boxes (`17x35` base unit).
const CACTUS_SMALL_BASE: [HitBox; 3] = [
    HitBox::new(0.0, 7.0, 5.0, 27.0),
    HitBox::new(4.0, 0.0, 6.0, 34.0),
    HitBox::new(10.0, 4.0, 7.0, 14.0),
];

/// Chromium `CACTUS_LARGE` sub-boxes (`25x47` base unit).
const CACTUS_LARGE_BASE: [HitBox; 3] = [
    HitBox::new(0.0, 12.0, 7.0, 35.0),
    HitBox::new(8.0, 0.0, 7.0, 46.0),
    HitBox::new(13.0, 10.0, 10.0, 35.0),
];

/// Chromium `PTERODACTYL` sub-boxes (`46x40` sprite).
const PTERO_BOXES: [HitBox; 5] = [
    HitBox::new(15.0, 15.0, 16.0, 5.0),
    HitBox::new(18.0, 21.0, 24.0, 6.0),
    HitBox::new(2.0, 14.0, 4.0, 3.0),
    HitBox::new(6.0, 10.0, 4.0, 7.0),
    HitBox::new(10.0, 8.0, 6.0, 9.0),
];

/// Scales Chromium's 3-box cactus hitbox to a 1-, 2-, or 3-cactus cluster width.
#[inline]
fn scaled_cactus_boxes(base: [HitBox; 3], count: u8, total_w: f32) -> [HitBox; 3] {
    if count <= 1 {
        return base;
    }
    let mut out = base;
    // Matches Chromium's `Obstacle.init` cluster hitbox expansion:
    // center box widens across interior cacti, right box shifts to the cluster's right flank.
    let extra = total_w - (base[0].w + base[1].w + base[2].w);
    out[1].w = (base[1].w + extra).max(base[1].w);
    out[2].x = (total_w - base[2].w).max(base[2].x);
    out
}

/// Checks Chromium-style outer AABB broadphase + inner multi-box narrowphase collision.
///
/// `dino_x` and `dino_y` are the top-left of the `44x47` (or `59x47` ducking) T-Rex sprite.
pub fn check_dino_collision(dino_x: f32, dino_y: f32, ducking: bool, obs: &Obstacle) -> bool {
    let dino_w = if ducking { 59.0 } else { 44.0 };
    let dino_h = 47.0;

    // 1. Broadphase outer AABB (1px Chromium margin)
    let outer_dino = HitBox::new(1.0, 1.0, dino_w - 2.0, dino_h - 2.0);
    let outer_obs = HitBox::new(1.0, 1.0, obs.w - 2.0, obs.h - 2.0);
    if !outer_dino.overlaps(dino_x, dino_y, outer_obs, obs.x, obs.y) {
        return false;
    }

    // 2. Narrowphase exact multi-box test
    let dino_boxes: &[HitBox] = if ducking {
        &DINO_DUCKING_BOXES
    } else {
        &DINO_RUNNING_BOXES
    };

    match obs.kind {
        ObstacleKind::Pterodactyl => {
            for &db in dino_boxes {
                for &ob in &PTERO_BOXES {
                    if db.overlaps(dino_x, dino_y, ob, obs.x, obs.y) {
                        return true;
                    }
                }
            }
            false
        }
        ObstacleKind::CactusSmall => {
            let obs_boxes = scaled_cactus_boxes(CACTUS_SMALL_BASE, obs.count, obs.w);
            for &db in dino_boxes {
                for &ob in &obs_boxes {
                    if db.overlaps(dino_x, dino_y, ob, obs.x, obs.y) {
                        return true;
                    }
                }
            }
            false
        }
        ObstacleKind::CactusLarge => {
            let obs_boxes = scaled_cactus_boxes(CACTUS_LARGE_BASE, obs.count, obs.w);
            for &db in dino_boxes {
                for &ob in &obs_boxes {
                    if db.overlaps(dino_x, dino_y, ob, obs.x, obs.y) {
                        return true;
                    }
                }
            }
            false
        }
    }
}
