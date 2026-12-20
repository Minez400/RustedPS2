//! Iluminacao per-vertex (`LightSystem`) calibrada para GS `Modulate` (0..=128) + Fog hardware GS.

use ps2::prelude::*;

use crate::levels::LevelLighting;

pub struct DynamicLighting {
    pub cfg: LevelLighting,
    pub fog_enabled: bool,
}

impl DynamicLighting {
    pub fn new(initial: LevelLighting, fog_enabled: bool) -> Self {
        Self {
            cfg: initial,
            fog_enabled,
        }
    }

    pub fn apply_level(&mut self, cfg: LevelLighting) {
        self.cfg = cfg;
        self.apply_fog();
        set_auto_sort_transparency(true);
    }

    pub fn set_fog_enabled(&mut self, enabled: bool) {
        self.fog_enabled = enabled;
        self.apply_fog();
    }

    pub fn apply_fog(&self) {
        if self.fog_enabled {
            set_fog_config(FogConfig::new(self.cfg.fog_color, self.cfg.fog_near, self.cfg.fog_far));
        } else {
            disable_fog();
        }
    }

    /// Atualiza os 4 slots do `LightSystem` em um unico lock (`set_light_system`).
    pub fn update_frame_lights(
        &self,
        t: f32,
        player_pos: [f32; 3],
        player_dashing: bool,
        goal_pos: [f32; 3],
        nearest_beacon: Option<([f32; 3], bool)>,
    ) {
        let cfg = self.cfg;
        let pulse = 0.90 + 0.10 * sin(t * 4.5);

        let key = LightSlot::directional(cfg.key_dir, cfg.key_col, cfg.key_int)
            .with_specular_rgb([0.16, 0.17, 0.19], 24.0);
        let rim = LightSlot::directional(cfg.rim_dir, cfg.rim_col, cfg.rim_int);

        let player_light = if player_dashing {
            LightSlot::point(
                [player_pos[0], player_pos[1] + 0.45, player_pos[2]],
                rgb(255, 206, 82),
                0.62,
                6.2,
            )
        } else {
            LightSlot::point(
                [player_pos[0], player_pos[1] + 0.45, player_pos[2]],
                rgb(106, 210, 255),
                0.58 * pulse,
                5.4,
            )
        };

        let g_dx = goal_pos[0] - player_pos[0];
        let g_dy = goal_pos[1] - player_pos[1];
        let g_dz = goal_pos[2] - player_pos[2];
        let g_d2 = g_dx * g_dx + g_dy * g_dy + g_dz * g_dz;

        let spot_light = match nearest_beacon {
            Some((bp, is_bounce)) if g_d2 > 100.0 => {
                let bpulse = 0.86 + 0.14 * sin(t * 5.2);
                let (col, inten) = if is_bounce {
                    (rgb(96, 255, 142), 0.54 * bpulse)
                } else {
                    (rgb(110, 222, 255), 0.60 * bpulse)
                };
                LightSlot::point([bp[0], bp[1] + 0.8, bp[2]], col, inten, 6.8)
            }
            _ => {
                let gpulse = 0.88 + 0.12 * sin(t * 3.4);
                LightSlot::point(goal_pos, rgb(255, 208, 80), 0.64 * gpulse, 7.2)
            }
        };

        let sys = LightSystem::new(cfg.ambient)
            .with_light(0, key)
            .with_light(1, rim)
            .with_light(2, player_light)
            .with_light(3, spot_light);
        set_light_system(sys);
    }
}

/// Converte cor sRGB (0..=255) para a escala de modulacao 1.0x do GS (`0..=128`, alpha `0x80`).
#[inline]
pub const fn tex_tint(c: Rgba32) -> Rgba32 {
    c.to_tint()
}

/// Converte cor sRGB com leve boost de luminosidade (`1.18x`) para cristais e detalhes brilhantes.
#[inline]
pub fn bright_tint(c: Rgba32) -> Rgba32 {
    c.to_tint().scale_rgb(1.18)
}
