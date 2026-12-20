//! High-quality Cornell Box scene with path-traced indirect GI, Fresnel floor sheen,
//! glass refraction + Beer-Lambert tint, brushed copper, chrome mirror, and soft area shadows.

use crate::math::{abs_f32, fast_inv_sqrt, sqrt_f32, Vec3};
pub use crate::scene_geom::{RoomTheme, ROOM_MAX_X, ROOM_MAX_Y, ROOM_MAX_Z, ROOM_MIN_X, ROOM_MIN_Y, ROOM_MIN_Z};
use crate::scene_geom::{intersect_aabb, BoxObj, Hit, Material, Sphere};

pub struct RoomScene {
    pub theme: RoomTheme,
    pub checker_floor: bool,
    pub light_pos: Vec3,
    pub light_radius: f32,
    pub max_bounces: u8,
    pub(crate) palette_cache: (Vec3, Vec3, Vec3, Vec3, Vec3),
    spheres: [Sphere; 3],
    boxes: [BoxObj; 2],
}

impl RoomScene {
    pub const fn new() -> Self {
        let mut s = Self {
            theme: RoomTheme::CornellClassic,
            checker_floor: true,
            light_pos: Vec3::new(0.0, ROOM_MAX_Y - 0.015, -0.22),
            light_radius: 0.42,
            max_bounces: 3,
            palette_cache: RoomTheme::CornellClassic.palette(),
            spheres: [
                Sphere::new(
                    Vec3::new(0.56, 0.55, -0.52),
                    0.55,
                    Material::Mirror {
                        tint: Vec3::new(0.95, 0.96, 0.98),
                        roughness: 0.015,
                    },
                ),
                Sphere::new(
                    Vec3::new(-0.62, 1.24, -0.70),
                    0.38,
                    Material::Glass {
                        tint: Vec3::new(0.90, 0.97, 1.00),
                        ior: 1.50,
                    },
                ),
                Sphere::new(
                    Vec3::new(-0.22, 0.31, 0.28),
                    0.31,
                    Material::GlossyMetal {
                        albedo: Vec3::new(0.92, 0.54, 0.30),
                        roughness: 0.14,
                        metallic: 0.72,
                    },
                ),
            ],
            boxes: [
                BoxObj {
                    bmin: Vec3::new(-0.98, 0.0, -1.06),
                    bmax: Vec3::new(-0.26, 0.86, -0.34),
                    mat: Material::Diffuse {
                        albedo: Vec3::ZERO,
                        gloss: 0.10,
                    },
                },
                BoxObj {
                    bmin: Vec3::new(0.45, 0.0, 0.32),
                    bmax: Vec3::new(0.95, 0.34, 0.82),
                    mat: Material::Diffuse {
                        albedo: Vec3::ZERO,
                        gloss: 0.22,
                    },
                },
            ],
        };
        s.refresh_theme_cache();
        s
    }

    pub const fn refresh_theme_cache(&mut self) {
        let pal = self.theme.palette();
        self.palette_cache = pal;
        self.boxes[0].mat = Material::Diffuse {
            albedo: Vec3::new(pal.2.x * 0.94, pal.2.y * 0.94, pal.2.z * 0.94),
            gloss: 0.10,
        };
        self.boxes[1].mat = Material::Diffuse {
            albedo: Vec3::new(pal.3.x * 0.86, pal.3.y * 0.86, pal.3.z * 0.86),
            gloss: 0.22,
        };
    }

    pub const fn cycle_theme(&mut self) {
        self.theme = self.theme.next();
        self.refresh_theme_cache();
    }

    fn hit_objects(&self, orig: Vec3, dir: Vec3, inv_dir: Vec3, t_max: f32) -> Option<Hit> {
        let mut best_t = t_max;
        let mut best: Option<Hit> = None;

        for s in &self.spheres {
            let oc = orig.sub(s.center);
            let half_b = oc.dot(dir);
            let c = oc.len_sq() - s.r_sq;
            let disc = half_b * half_b - c;
            if disc <= 0.0 {
                continue;
            }
            let sq = sqrt_f32(disc);
            let mut t = -half_b - sq;
            if t < 0.002 || t >= best_t {
                t = -half_b + sq;
                if t < 0.002 || t >= best_t {
                    continue;
                }
            }
            best_t = t;
            let pos = orig.add(dir.scale(t));
            let outward = pos.sub(s.center).scale(s.inv_r);
            let front_face = dir.dot(outward) < 0.0;
            let normal = if front_face { outward } else { outward.scale(-1.0) };
            best = Some(Hit {
                t,
                pos,
                normal,
                mat: s.mat,
                front_face,
            });
        }

        for b in &self.boxes {
            if let Some((t_box, n_box)) = intersect_aabb(orig, inv_dir, b.bmin, b.bmax, best_t) {
                best_t = t_box;
                best = Some(Hit {
                    t: best_t,
                    pos: orig.add(dir.scale(t_box)),
                    normal: n_box,
                    mat: b.mat,
                    front_face: true,
                });
            }
        }

        best
    }

    pub(crate) fn intersect_scene(&self, orig: Vec3, dir: Vec3) -> Option<Hit> {
        let (left_c, right_c, back_c, base_c, light_c) = self.palette_cache;
        let inv_dir = crate::scene_geom::safe_inv_dir(dir);
        let mut best = self.hit_objects(orig, dir, inv_dir, 64.0);
        let mut best_t = best.as_ref().map(|h| h.t).unwrap_or(64.0);

        let inv_x = inv_dir.x;
        if inv_x != 0.0 {
            let (x_plane, nx, col) = if dir.x < 0.0 {
                (ROOM_MIN_X, Vec3::new(1.0, 0.0, 0.0), left_c)
            } else {
                (ROOM_MAX_X, Vec3::new(-1.0, 0.0, 0.0), right_c)
            };
            let t = (x_plane - orig.x) * inv_x;
            if t > 0.002 && t < best_t {
                best_t = t;
                best = Some(Hit {
                    t,
                    pos: orig.add(dir.scale(t)),
                    normal: nx,
                    mat: Material::Diffuse { albedo: col, gloss: 0.04 },
                    front_face: true,
                });
            }
        }

        let inv_y = inv_dir.y;
        if inv_y != 0.0 {
            if dir.y < 0.0 {
                let t = (ROOM_MIN_Y - orig.y) * inv_y;
                if t > 0.002 && t < best_t {
                    best_t = t;
                    let pos = orig.add(dir.scale(t));
                    let (albedo, gloss) = if self.checker_floor {
                        let cx = (pos.x * 2.5 + 100.0) as i32;
                        let cz = (pos.z * 2.5 + 100.0) as i32;
                        if ((cx + cz) & 1) == 0 {
                            (base_c, 0.20)
                        } else {
                            (base_c.scale(0.36), 0.34)
                        }
                    } else {
                        (base_c, 0.16)
                    };
                    best = Some(Hit {
                        t,
                        pos,
                        normal: Vec3::new(0.0, 1.0, 0.0),
                        mat: Material::Diffuse { albedo, gloss },
                        front_face: true,
                    });
                }
            } else {
                let t = (ROOM_MAX_Y - orig.y) * inv_y;
                if t > 0.002 && t < best_t {
                    best_t = t;
                    let pos = orig.add(dir.scale(t));
                    let dx = abs_f32(pos.x - self.light_pos.x);
                    let dz = abs_f32(pos.z - self.light_pos.z);
                    let mat = if dx <= self.light_radius && dz <= self.light_radius {
                        Material::Emissive(light_c.scale(3.4))
                    } else if dx <= self.light_radius + 0.06 && dz <= self.light_radius + 0.06 {
                        Material::Diffuse {
                            albedo: Vec3::splat(0.14),
                            gloss: 0.1,
                        }
                    } else {
                        Material::Diffuse { albedo: base_c, gloss: 0.02 }
                    };
                    best = Some(Hit {
                        t,
                        pos,
                        normal: Vec3::new(0.0, -1.0, 0.0),
                        mat,
                        front_face: true,
                    });
                }
            }
        }

        let inv_z = inv_dir.z;
        if inv_z != 0.0 {
            let z_plane = if dir.z < 0.0 { ROOM_MIN_Z } else { ROOM_MAX_Z };
            let t = (z_plane - orig.z) * inv_z;
            if t > 0.002 && t < best_t {
                let pos = orig.add(dir.scale(t));
                let (nz, mat) = if dir.z < 0.0 {
                    // Subtle framed dark trim rectangle on back wall for extra depth cues
                    let in_frame = abs_f32(pos.x) < 0.72 && pos.y > 1.25 && pos.y < 1.98;
                    let border = in_frame
                        && (abs_f32(pos.x) > 0.67 || pos.y < 1.30 || pos.y > 1.93);
                    let col = if border {
                        Vec3::splat(0.18)
                    } else if in_frame {
                        back_c.scale(0.86)
                    } else {
                        back_c
                    };
                    (
                        Vec3::new(0.0, 0.0, 1.0),
                        Material::Diffuse { albedo: col, gloss: 0.05 },
                    )
                } else {
                    (
                        Vec3::new(0.0, 0.0, -1.0),
                        Material::Diffuse {
                            albedo: base_c.scale(0.38),
                            gloss: 0.02,
                        },
                    )
                };
                best = Some(Hit {
                    t,
                    pos,
                    normal: nz,
                    mat,
                    front_face: true,
                });
            }
        }

        best
    }

    /// Evaluates shadow attenuation with early-out on first opaque occluder (skips normal/pos math).
    pub(crate) fn shadow_visibility(&self, p: Vec3, n: Vec3, l_pos: Vec3) -> Vec3 {
        let to_l = l_pos.sub(p);
        let dist_sq = to_l.len_sq();
        if dist_sq <= 1e-6 {
            return Vec3::splat(1.0);
        }
        let inv_d = fast_inv_sqrt(dist_sq);
        let l_dir = to_l.scale(inv_d);
        let max_t = dist_sq * inv_d - 0.01;
        let orig = p.add(n.scale(0.004));
        let inv_dir = crate::scene_geom::safe_inv_dir(l_dir);

        let mut vis = Vec3::splat(1.0);
        for b in &self.boxes {
            if crate::scene_geom::intersect_aabb_any(orig, inv_dir, b.bmin, b.bmax, max_t) {
                return Vec3::ZERO;
            }
        }
        for s in &self.spheres {
            let oc = orig.sub(s.center);
            let half_b = oc.dot(l_dir);
            let c = oc.len_sq() - s.r_sq;
            let disc = half_b * half_b - c;
            if disc <= 0.0 {
                continue;
            }
            let sq = sqrt_f32(disc);
            let t0 = -half_b - sq;
            let t1 = -half_b + sq;
            let hit = (t0 > 0.002 && t0 < max_t) || (t1 > 0.002 && t1 < max_t);
            if hit {
                match s.mat {
                    Material::Glass { tint, .. } => vis = vis.mul(tint.scale(0.42)),
                    _ => return Vec3::ZERO,
                }
            }
        }
        vis
    }
}
