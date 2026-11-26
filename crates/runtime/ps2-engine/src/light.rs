//! Multi-light Gouraud evaluator matching PlayStation 2 VU1 lighting conventions (ambient + up to 3 directionals).

use ps2_formats::Rgba32;
use ps2_vu::math::Vec4;

pub const MAX_DIRECTIONAL_LIGHTS: usize = 3;

#[derive(Clone, Copy, Debug)]
pub struct DirectionalLight {
    pub direction: Vec4,
    pub color: [f32; 3],
    pub intensity: f32,
    pub enabled: bool,
}

impl DirectionalLight {
    pub const DISABLED: Self = Self {
        direction: Vec4::dir(0.0, 1.0, 0.0),
        color: [0.0; 3],
        intensity: 0.0,
        enabled: false,
    };

    pub fn new(direction: Vec4, color: Rgba32, intensity: f32) -> Self {
        Self {
            direction: direction.normalize3(),
            color: [
                (color.r as f32) / 255.0,
                (color.g as f32) / 255.0,
                (color.b as f32) / 255.0,
            ],
            intensity,
            enabled: true,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LightRig {
    pub ambient_rgb: [f32; 3],
    pub lights: [DirectionalLight; MAX_DIRECTIONAL_LIGHTS],
}

impl LightRig {
    pub fn default_studio() -> Self {
        Self {
            ambient_rgb: [0.22, 0.25, 0.30],
            lights: [
                DirectionalLight::new(Vec4::dir(0.45, 0.75, 0.55), Rgba32::new(255, 245, 230, 0x80), 0.85),
                DirectionalLight::new(Vec4::dir(-0.6, -0.2, 0.4), Rgba32::new(110, 150, 255, 0x80), 0.35),
                DirectionalLight::DISABLED,
            ],
        }
    }

    pub fn clear_lights(&mut self) {
        self.lights = [DirectionalLight::DISABLED; MAX_DIRECTIONAL_LIGHTS];
    }

    pub fn set_light(&mut self, slot: usize, light: DirectionalLight) {
        if slot < MAX_DIRECTIONAL_LIGHTS {
            self.lights[slot] = light;
        }
    }

    /// Evaluates ambient + enabled directional lights for a surface normal and base vertex tint.
    /// Outputs GS-ready `Rgba32` (`alpha = 0x80` = 1.0 opacity).
    pub fn shade_gouraud(&self, world_normal: Vec4, tint: Rgba32) -> Rgba32 {
        let mut r = self.ambient_rgb[0];
        let mut g = self.ambient_rgb[1];
        let mut b = self.ambient_rgb[2];

        let mut i = 0;
        while i < MAX_DIRECTIONAL_LIGHTS {
            let l = self.lights[i];
            if l.enabled {
                let ndotl = world_normal.dot3(l.direction);
                if ndotl > 0.0 {
                    let contrib = ndotl * l.intensity;
                    r += l.color[0] * contrib;
                    g += l.color[1] * contrib;
                    b += l.color[2] * contrib;
                }
            }
            i += 1;
        }

        let cr = ((tint.r as f32) * r.clamp(0.0, 1.0)) as u8;
        let cg = ((tint.g as f32) * g.clamp(0.0, 1.0)) as u8;
        let cb = ((tint.b as f32) * b.clamp(0.0, 1.0)) as u8;
        Rgba32::new(cr, cg, cb, tint.a)
    }
}

impl Default for LightRig {
    fn default() -> Self {
        Self::default_studio()
    }
}
