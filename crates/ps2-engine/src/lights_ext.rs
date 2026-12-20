//! Extended 4-light hardware/software lighting model (Ambient, Directional, Point, Specular).

use ps2_formats::Rgba32;
use ps2_vu::math::Vec4;
use ps2_vu::trig::{rsqrt_f32, sqrt_f32};

pub const MAX_HARDWARE_LIGHTS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightType {
    Directional,
    Point,
}

#[derive(Clone, Copy, Debug)]
pub struct LightSlot {
    pub enabled: bool,
    pub kind: LightType,
    pub position: [f32; 3],
    pub direction: [f32; 3],
    pub diffuse: [f32; 3],
    pub specular: [f32; 3],
    pub shininess: f32,
    /// `[constant, linear, quadratic]` attenuation coefficients for Point lights.
    pub attenuation: [f32; 3],
}

impl LightSlot {
    pub const DISABLED: Self = Self {
        enabled: false,
        kind: LightType::Directional,
        position: [0.0; 3],
        direction: [0.0, 1.0, 0.0],
        diffuse: [0.0; 3],
        specular: [0.0; 3],
        shininess: 16.0,
        attenuation: [1.0, 0.0, 0.0],
    };

    /// Creates an enabled directional light with normalized `dir`, `color`, and `intensity`.
    pub fn directional(dir: [f32; 3], color: Rgba32, intensity: f32) -> Self {
        let inten = intensity.max(0.0);
        let d = Vec4::dir(dir[0], dir[1], dir[2]).normalize3();
        let rgb = color.to_rgb_f32();
        Self {
            enabled: true,
            kind: LightType::Directional,
            position: [0.0; 3],
            direction: [d.x, d.y, d.z],
            diffuse: [rgb[0] * inten, rgb[1] * inten, rgb[2] * inten],
            specular: [0.0; 3],
            shininess: 16.0,
            attenuation: [1.0, 0.0, 0.0],
        }
    }

    /// Creates an enabled point light at `pos` with `color`, `intensity`, and falloff `range`.
    pub fn point(pos: [f32; 3], color: Rgba32, intensity: f32, range: f32) -> Self {
        let inten = intensity.max(0.0);
        let r = range.max(0.5);
        let rgb = color.to_rgb_f32();
        Self {
            enabled: true,
            kind: LightType::Point,
            position: pos,
            direction: [0.0, 1.0, 0.0],
            diffuse: [rgb[0] * inten, rgb[1] * inten, rgb[2] * inten],
            specular: [0.0; 3],
            shininess: 16.0,
            attenuation: [1.0, 2.0 / r, 1.0 / (r * r)],
        }
    }

    /// Adds a Blinn-Phong specular highlight (`color * intensity`) with `shininess` exponent.
    #[inline]
    pub fn with_specular(mut self, color: Rgba32, intensity: f32, shininess: f32) -> Self {
        let inten = intensity.max(0.0);
        let rgb = color.to_rgb_f32();
        self.specular = [rgb[0] * inten, rgb[1] * inten, rgb[2] * inten];
        self.shininess = shininess.max(1.0);
        self
    }

    /// Adds a raw RGB Blinn-Phong specular term and `shininess` exponent.
    #[inline]
    pub const fn with_specular_rgb(mut self, specular: [f32; 3], shininess: f32) -> Self {
        self.specular = specular;
        self.shininess = shininess;
        self
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LightSystem {
    pub ambient: [f32; 3],
    pub lights: [LightSlot; MAX_HARDWARE_LIGHTS],
}

impl LightSystem {
    pub const fn new(ambient: [f32; 3]) -> Self {
        Self {
            ambient,
            lights: [LightSlot::DISABLED; MAX_HARDWARE_LIGHTS],
        }
    }

    pub fn set_light(&mut self, index: usize, slot: LightSlot) {
        if let Some(target) = self.lights.get_mut(index) {
            *target = slot;
        }
    }

    /// Fluent builder setter returning `self` with `index` configured.
    #[inline]
    pub fn with_light(mut self, index: usize, slot: LightSlot) -> Self {
        self.set_light(index, slot);
        self
    }

    #[inline]
    pub fn prepare(&self) -> PreparedLightSystem {
        PreparedLightSystem::from_system(self)
    }

    /// Evaluates Ambient + Directional/Point Diffuse + Blinn-Phong Specular for a world vertex.
    pub fn shade_vertex(
        &self,
        world_pos: [f32; 3],
        world_normal: [f32; 3],
        eye_pos: [f32; 3],
        base_color: Rgba32,
    ) -> Rgba32 {
        let prep = self.prepare();
        let n = Vec4::dir(world_normal[0], world_normal[1], world_normal[2]).normalize3();
        let dir_diff = prep.eval_directional_diffuse([n.x, n.y, n.z]);
        prep.shade_vertex_prelit(dir_diff, world_pos, [n.x, n.y, n.z], eye_pos, base_color)
    }
}

#[derive(Clone, Copy)]
struct PreparedLight {
    enabled: bool,
    kind: LightType,
    pos_or_dir: [f32; 3],
    diffuse: [f32; 3],
    specular: [f32; 3],
    spec_exp: u32,
    has_spec: bool,
    attenuation: [f32; 3],
    max_dist_sq: f32,
}

impl PreparedLight {
    const DISABLED: Self = Self {
        enabled: false,
        kind: LightType::Directional,
        pos_or_dir: [0.0, 1.0, 0.0],
        diffuse: [0.0; 3],
        specular: [0.0; 3],
        spec_exp: 16,
        has_spec: false,
        attenuation: [1.0, 0.0, 0.0],
        max_dist_sq: f32::INFINITY,
    };
}

/// Frame-cached light parameters avoiding per-vertex directional normalizations & out-of-range point math.
#[derive(Clone, Copy)]
pub struct PreparedLightSystem {
    ambient: [f32; 3],
    lights: [PreparedLight; MAX_HARDWARE_LIGHTS],
    any_point: bool,
    any_spec: bool,
}

impl PreparedLightSystem {
    pub const EMPTY: Self = Self {
        ambient: [0.0; 3],
        lights: [PreparedLight::DISABLED; MAX_HARDWARE_LIGHTS],
        any_point: false,
        any_spec: false,
    };

    pub fn from_system(sys: &LightSystem) -> Self {
        let mut lights = [PreparedLight::DISABLED; MAX_HARDWARE_LIGHTS];
        let mut any_point = false;
        let mut any_spec = false;
        let mut i = 0;
        while i < MAX_HARDWARE_LIGHTS {
            let src = sys.lights[i];
            if src.enabled {
                let spec_max = src.specular[0].max(src.specular[1]).max(src.specular[2]);
                let has_spec = spec_max > 1e-4;
                if has_spec {
                    any_spec = true;
                }
                let (pos_or_dir, max_dist_sq) = match src.kind {
                    LightType::Directional => {
                        let d = Vec4::dir(src.direction[0], src.direction[1], src.direction[2])
                            .normalize3();
                        ([d.x, d.y, d.z], f32::INFINITY)
                    }
                    LightType::Point => {
                        any_point = true;
                        // Skip point lights once attenuation denominator k > 24 (~4% light cutoff).
                        let mut cut_d = 128.0f32;
                        if src.attenuation[2] > 1e-5 {
                            cut_d = sqrt_f32((24.0 / src.attenuation[2]).max(1.0));
                        } else if src.attenuation[1] > 1e-5 {
                            cut_d = 24.0 / src.attenuation[1];
                        }
                        (src.position, cut_d * cut_d)
                    }
                };
                lights[i] = PreparedLight {
                    enabled: true,
                    kind: src.kind,
                    pos_or_dir,
                    diffuse: src.diffuse,
                    specular: src.specular,
                    spec_exp: (src.shininess.max(1.0) as u32).min(128),
                    has_spec,
                    attenuation: src.attenuation,
                    max_dist_sq,
                };
            }
            i += 1;
        }
        Self {
            ambient: sys.ambient,
            lights,
            any_point,
            any_spec,
        }
    }

    #[inline]
    pub const fn needs_per_vertex(&self) -> bool {
        self.any_point || self.any_spec
    }

    /// Evaluates Ambient + all Directional diffuse terms ONCE per face normal `n` (assumed unit length).
    #[inline]
    pub fn eval_directional_diffuse(&self, n: [f32; 3]) -> [f32; 3] {
        let mut acc = self.ambient;
        let mut i = 0;
        while i < MAX_HARDWARE_LIGHTS {
            let l = self.lights[i];
            if l.enabled && matches!(l.kind, LightType::Directional) {
                let ndl = n[0] * l.pos_or_dir[0] + n[1] * l.pos_or_dir[1] + n[2] * l.pos_or_dir[2];
                if ndl > 0.0 {
                    acc[0] += l.diffuse[0] * ndl;
                    acc[1] += l.diffuse[1] * ndl;
                    acc[2] += l.diffuse[2] * ndl;
                }
            }
            i += 1;
        }
        acc
    }

    /// Fast per-face color when no point lights or specular highlights are active.
    #[inline]
    pub fn shade_flat_from_diffuse(dir_diff: [f32; 3], base_color: Rgba32) -> Rgba32 {
        let r = ((base_color.r as f32) * dir_diff[0].clamp(0.0, 1.0)).clamp(0.0, 255.0) as u8;
        let g = ((base_color.g as f32) * dir_diff[1].clamp(0.0, 1.0)).clamp(0.0, 255.0) as u8;
        let b = ((base_color.b as f32) * dir_diff[2].clamp(0.0, 1.0)).clamp(0.0, 255.0) as u8;
        Rgba32::new(r, g, b, base_color.a)
    }

    /// Evaluates Point lights + Blinn-Phong specular on top of precomputed `dir_diff` for one vertex.
    #[inline]
    pub fn shade_vertex_prelit(
        &self,
        dir_diff: [f32; 3],
        world_pos: [f32; 3],
        n: [f32; 3],
        eye_pos: [f32; 3],
        base_color: Rgba32,
    ) -> Rgba32 {
        let mut acc = dir_diff;
        let mut spec_acc = [0.0f32; 3];
        let mut view_v: Option<[f32; 3]> = None;

        let mut i = 0;
        while i < MAX_HARDWARE_LIGHTS {
            let l = self.lights[i];
            if !l.enabled {
                i += 1;
                continue;
            }
            match l.kind {
                LightType::Directional => {
                    if l.has_spec {
                        let ndl = n[0] * l.pos_or_dir[0] + n[1] * l.pos_or_dir[1] + n[2] * l.pos_or_dir[2];
                        if ndl > 0.0 {
                            let vv = *view_v.get_or_insert_with(|| {
                                let vx = eye_pos[0] - world_pos[0];
                                let vy = eye_pos[1] - world_pos[1];
                                let vz = eye_pos[2] - world_pos[2];
                                let inv_v = rsqrt_f32(vx * vx + vy * vy + vz * vz);
                                [vx * inv_v, vy * inv_v, vz * inv_v]
                            });
                            let hx = l.pos_or_dir[0] + vv[0];
                            let hy = l.pos_or_dir[1] + vv[1];
                            let hz = l.pos_or_dir[2] + vv[2];
                            let inv_h = rsqrt_f32(hx * hx + hy * hy + hz * hz);
                            let ndh = ((n[0] * hx + n[1] * hy + n[2] * hz) * inv_h).max(0.0);
                            if ndh > 0.0 {
                                let sf = pow_u32(ndh, l.spec_exp);
                                spec_acc[0] += l.specular[0] * sf;
                                spec_acc[1] += l.specular[1] * sf;
                                spec_acc[2] += l.specular[2] * sf;
                            }
                        }
                    }
                }
                LightType::Point => {
                    let dx = l.pos_or_dir[0] - world_pos[0];
                    let dy = l.pos_or_dir[1] - world_pos[1];
                    let dz = l.pos_or_dir[2] - world_pos[2];
                    let d2 = dx * dx + dy * dy + dz * dz;
                    if d2 <= l.max_dist_sq {
                        let inv_d = if d2 > 1e-8 { rsqrt_f32(d2) } else { 1.0e4 };
                        let lx = dx * inv_d;
                        let ly = dy * inv_d;
                        let lz = dz * inv_d;
                        let ndl = n[0] * lx + n[1] * ly + n[2] * lz;
                        if ndl > 0.0 {
                            let dist = d2 * inv_d;
                            let k = l.attenuation[0]
                                + l.attenuation[1] * dist
                                + l.attenuation[2] * d2;
                            let atten = (1.0 / k.max(1e-4)).min(1.0);
                            let f = ndl * atten;
                            acc[0] += l.diffuse[0] * f;
                            acc[1] += l.diffuse[1] * f;
                            acc[2] += l.diffuse[2] * f;
                            if l.has_spec {
                                let vv = *view_v.get_or_insert_with(|| {
                                    let vx = eye_pos[0] - world_pos[0];
                                    let vy = eye_pos[1] - world_pos[1];
                                    let vz = eye_pos[2] - world_pos[2];
                                    let inv_v = rsqrt_f32(vx * vx + vy * vy + vz * vz);
                                    [vx * inv_v, vy * inv_v, vz * inv_v]
                                });
                                let hx = lx + vv[0];
                                let hy = ly + vv[1];
                                let hz = lz + vv[2];
                                let inv_h = rsqrt_f32(hx * hx + hy * hy + hz * hz);
                                let ndh = ((n[0] * hx + n[1] * hy + n[2] * hz) * inv_h).max(0.0);
                                if ndh > 0.0 {
                                    let sf = pow_u32(ndh, l.spec_exp) * atten;
                                    spec_acc[0] += l.specular[0] * sf;
                                    spec_acc[1] += l.specular[1] * sf;
                                    spec_acc[2] += l.specular[2] * sf;
                                }
                            }
                        }
                    }
                }
            }
            i += 1;
        }

        let r = ((base_color.r as f32) * acc[0].clamp(0.0, 1.0) + spec_acc[0] * 255.0).clamp(0.0, 255.0) as u8;
        let g = ((base_color.g as f32) * acc[1].clamp(0.0, 1.0) + spec_acc[1] * 255.0).clamp(0.0, 255.0) as u8;
        let b = ((base_color.b as f32) * acc[2].clamp(0.0, 1.0) + spec_acc[2] * 255.0).clamp(0.0, 255.0) as u8;
        Rgba32::new(r, g, b, base_color.a)
    }
}

#[inline]
fn pow_u32(mut base: f32, mut exp: u32) -> f32 {
    let mut res = 1.0f32;
    while exp > 0 {
        if (exp & 1) != 0 {
            res *= base;
        }
        base *= base;
        exp >>= 1;
    }
    res
}
