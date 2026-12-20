//! Obstacle fairness spawner, dust puffs, clouds, and Day/Night sky motion for `DinoGame`.

use crate::game::DinoGame;
use crate::game_types::{
    DustPuff, GamePhase, Obstacle, ObstacleKind, ThemeMode, BASE_SPEED, GROUND_Y,
};

impl DinoGame {
    pub(crate) fn spawn_dust(&mut self, origin_x: f32, origin_y: f32, count: usize, spread: f32) {
        let mut spawned = 0;
        for p in &mut self.dust {
            if spawned >= count {
                break;
            }
            if !p.active {
                let r1 = self.rng.next_f32();
                let r2 = self.rng.next_f32();
                *p = DustPuff {
                    x: origin_x + (r1 - 0.5) * 14.0 * spread,
                    y: origin_y - r2 * 4.0,
                    vx: -self.speed * 0.30 - r1 * 55.0 * spread,
                    vy: -24.0 - r2 * 60.0 * spread,
                    life: 0.20 + r1 * 0.14,
                    max_life: 0.34,
                    size: 2.0 + r2 * 2.5,
                    active: true,
                };
                spawned += 1;
            }
        }
    }

    pub(crate) fn step_dust(&mut self, dt: f32) {
        for p in &mut self.dust {
            if !p.active {
                continue;
            }
            p.life -= dt;
            if p.life <= 0.0 {
                p.active = false;
                continue;
            }
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.vy += 220.0 * dt;
        }
    }

    pub(crate) fn step_night_blend(&mut self, dt: f32, screen_w: f32) {
        let target_night = match self.theme_mode {
            ThemeMode::Day => 0.0,
            ThemeMode::Night => 1.0,
            ThemeMode::Auto => if self.night_active { 1.0 } else { 0.0 },
        };
        let blend_step = dt * 1.35;
        if self.night_blend < target_night {
            self.night_blend = (self.night_blend + blend_step).min(target_night);
        } else if self.night_blend > target_night {
            self.night_blend = (self.night_blend - blend_step).max(target_night);
        }

        if self.night_blend > 0.02 {
            let drift = if self.phase == GamePhase::Playing {
                self.speed / BASE_SPEED
            } else {
                0.35
            };
            self.moon_x -= 15.0 * drift * dt;
            if self.moon_x < -44.0 {
                self.moon_x = screen_w + 30.0;
            }
            for s in &mut self.stars {
                s.x -= 18.0 * drift * dt;
                if s.x < -12.0 {
                    s.x = screen_w + 10.0 + self.rng.next_f32() * 40.0;
                    s.y = 58.0 + self.rng.next_f32() * 92.0;
                }
            }
        }
    }

    pub(crate) fn step_clouds(&mut self, dt: f32, screen_w: f32, speed: f32) {
        for i in 0..self.clouds.len() {
            self.clouds[i].x -= speed * self.clouds[i].speed_mul * dt;
            if self.clouds[i].x < -64.0 {
                self.clouds[i].x = screen_w + 32.0 + self.rng.next_f32() * 110.0;
                self.clouds[i].y = 54.0 + self.rng.next_f32() * 92.0;
            }
        }
    }

    fn rightmost_obstacle_edge(&self) -> f32 {
        let mut max_x = 0.0f32;
        for obs in &self.obstacles {
            if obs.active {
                let end = obs.x + obs.w;
                if end > max_x {
                    max_x = end;
                }
            }
        }
        max_x
    }

    fn pick_obstacle_kind(&mut self) -> ObstacleKind {
        let allow_ptero = self.score >= 300 || self.speed >= 460.0;
        for _ in 0..6 {
            let roll = self.rng.range_u32(0, 100);
            let candidate = if allow_ptero && roll >= 74 {
                ObstacleKind::Pterodactyl
            } else if roll >= 38 {
                ObstacleKind::CactusLarge
            } else {
                ObstacleKind::CactusSmall
            };
            let dup = self.recent_kinds[0] == Some(candidate)
                && self.recent_kinds[1] == Some(candidate);
            if !dup {
                return candidate;
            }
        }
        ObstacleKind::CactusSmall
    }

    pub(crate) fn try_spawn_obstacle(&mut self, screen_w: f32) {
        if self.rightmost_obstacle_edge() > screen_w - self.spawn_gap {
            return;
        }
        let kind = self.pick_obstacle_kind();
        let speed_pf = self.speed / 60.0;
        let max_cluster: u8 = if speed_pf >= 7.8 {
            3
        } else if speed_pf >= 6.4 {
            2
        } else {
            1
        };

        let (count, w, h, y, speed_offset) = match kind {
            ObstacleKind::CactusSmall => {
                let c = (self.rng.range_u32(1, u32::from(max_cluster) + 1) as u8).clamp(1, 3);
                (c, 17.0 * f32::from(c), 35.0, GROUND_Y - 35.0, 0.0)
            }
            ObstacleKind::CactusLarge => {
                let c = (self.rng.range_u32(1, u32::from(max_cluster) + 1) as u8).clamp(1, 3);
                let c = if c == 3 && speed_pf < 9.0 { 2 } else { c };
                (c, 25.0 * f32::from(c), 47.0, GROUND_Y - 47.0, 0.0)
            }
            ObstacleKind::Pterodactyl => {
                let lane = self.rng.range_u32(0, 3);
                let py = match lane {
                    0 => GROUND_Y - 40.0,
                    1 => GROUND_Y - 66.0,
                    _ => GROUND_Y - 96.0,
                };
                let off = if self.rng.range_u32(0, 2) == 0 { 48.0 } else { -36.0 };
                (1, 46.0, 40.0, py, off)
            }
        };

        let variants = [
            self.rng.range_u32(0, 3) as u8,
            self.rng.range_u32(0, 3) as u8,
            self.rng.range_u32(0, 3) as u8,
        ];

        for slot in &mut self.obstacles {
            if !slot.active {
                *slot = Obstacle {
                    x: screen_w + 24.0,
                    y,
                    w,
                    h,
                    kind,
                    count,
                    variants,
                    speed_offset,
                    wing_timer: 0.0,
                    wing_frame: 0,
                    active: true,
                };
                self.recent_kinds[1] = self.recent_kinds[0];
                self.recent_kinds[0] = Some(kind);

                let min_gap = w * speed_pf * 0.14 + self.speed * 0.44 + 115.0;
                let max_gap = min_gap * 1.55;
                self.spawn_gap = min_gap + self.rng.next_f32() * (max_gap - min_gap);
                break;
            }
        }
    }
}
