//! Direct lighting (NEE), soft area shadows, indirect Monte Carlo GI, mirror, metal, and Beer-Lambert glass shading.

use crate::math::{
    clamp_vec, cosine_hemisphere, fast_inv_sqrt, schlick_fresnel, FastRng, Vec3,
};
use crate::scene::RoomScene;
use crate::scene_geom::{jitter_cone, Hit, Material, ROOM_MAX_X, ROOM_MIN_X};

impl RoomScene {
    fn shade_direct(&self, hit: &Hit, view_dir: Vec3, high_quality: bool, rng: &mut FastRng) -> Vec3 {
        let (left_c, right_c, _, _, light_c) = self.palette_cache;
        let l_pos = if high_quality {
            Vec3::new(
                self.light_pos.x + rng.signed_f32() * self.light_radius * 0.92,
                self.light_pos.y,
                self.light_pos.z + rng.signed_f32() * self.light_radius * 0.92,
            )
        } else {
            self.light_pos
        };

        let to_l = l_pos.sub(hit.pos);
        let raw_d_sq = to_l.len_sq();
        let inv_d = if raw_d_sq > 1e-8 {
            fast_inv_sqrt(raw_d_sq)
        } else {
            0.0
        };
        let l_dir = to_l.scale(inv_d);
        let d_sq = raw_d_sq.max(0.08);
        let n_dot_l = hit.normal.dot(l_dir).max(0.0);

        let vis = if n_dot_l > 0.0 {
            self.shadow_visibility(hit.pos, hit.normal, l_pos)
        } else {
            Vec3::ZERO
        };

        let atten = 4.2 / (1.0 + 0.34 * d_sq);
        let (albedo, gloss) = match hit.mat {
            Material::Diffuse { albedo, gloss } => (albedo, gloss),
            Material::GlossyMetal { albedo, .. } => (albedo.scale(0.55), 0.38),
            _ => (Vec3::ZERO, 0.0),
        };

        let mut col = if !high_quality {
            // Fast interactive bleed hint so 60 FPS preview already shows Cornell tinting.
            let lw = ((ROOM_MAX_X - hit.pos.x) / (ROOM_MAX_X - ROOM_MIN_X)).clamp(0.0, 1.0);
            let rw = 1.0 - lw;
            let bleed = left_c.scale(lw * lw * 0.16).add(right_c.scale(rw * rw * 0.16));
            albedo.mul(Vec3::splat(0.10).add(bleed))
        } else {
            // Tiny floor fill while Monte Carlo GI handles true wall color bleeding.
            albedo.scale(0.025)
        };

        if vis.x > 0.0 || vis.y > 0.0 || vis.z > 0.0 {
            let light_rad = light_c.mul(vis).scale(atten);
            let diff = albedo.mul(light_rad).scale(n_dot_l);
            let half_v = l_dir.sub(view_dir).normalize();
            let s = hit.normal.dot(half_v).max(0.0);
            let s4 = s * s * s * s;
            let spec = light_rad.scale(s4 * s4 * s4 * gloss);
            col = col.add(diff).add(spec);
        }
        col
    }

    /// Iterative path/ray tracer supporting NEE direct lighting, cosine-weighted diffuse GI,
    /// Fresnel glossy floor sheen, microfacet brushed metal, chrome mirror, and refractive glass.
    pub fn trace_ray(&self, mut orig: Vec3, mut dir: Vec3, high_quality: bool, rng: &mut FastRng) -> Vec3 {
        let mut accum = Vec3::ZERO;
        let mut throughput = Vec3::splat(1.0);
        let max_d = self.max_bounces.clamp(1, 4);
        let mut specular_bounce = true;
        // Glass transmission needs enter + exit + background hit (2 extra steps) so max_bounces=1 never goes pitch black.
        let mut glass_bonus = 2u8;
        let mut depth = 0u8;

        while depth <= max_d {
            let Some(hit) = self.intersect_scene(orig, dir) else {
                break;
            };

            match hit.mat {
                Material::Emissive(emit) => {
                    if specular_bounce {
                        accum = accum.add(throughput.mul(emit));
                    }
                    break;
                }
                Material::Diffuse { albedo, gloss } => {
                    let mut direct = self.shade_direct(&hit, dir, high_quality, rng);
                    if depth > 0 {
                        direct = clamp_vec(direct, 2.4);
                    }
                    accum = accum.add(throughput.mul(direct));

                    if !high_quality || depth >= max_d {
                        break;
                    }

                    // Fresnel glossy clear-coat chance on polished tiles/plinths
                    let cos_v = (-dir.dot(hit.normal)).max(0.0);
                    let fres = schlick_fresnel(cos_v, 0.04) * (gloss * 2.2).clamp(0.0, 0.85);
                    if fres > 0.02 && rng.next_f32() < fres {
                        let refl = dir.reflect(hit.normal).normalize();
                        dir = jitter_cone(refl, 0.04, rng);
                        orig = hit.pos.add(hit.normal.scale(0.003));
                        throughput = throughput.scale(0.85);
                        specular_bounce = true;
                    } else {
                        throughput = throughput.mul(albedo);
                        // Terminate very dark bounces early for speed
                        if throughput.x.max(throughput.y).max(throughput.z) < 0.03 {
                            break;
                        }
                        dir = cosine_hemisphere(hit.normal, rng.next_f32(), rng.next_f32());
                        orig = hit.pos.add(hit.normal.scale(0.003));
                        specular_bounce = false;
                    }
                }
                Material::Mirror { tint, roughness } => {
                    if depth == 0 || !high_quality {
                        let spec = self.mirror_highlight(&hit, dir);
                        accum = accum.add(throughput.mul(spec));
                    }
                    throughput = throughput.mul(tint);
                    let refl = dir.reflect(hit.normal).normalize();
                    dir = if high_quality && roughness > 0.0 {
                        jitter_cone(refl, roughness, rng)
                    } else {
                        refl
                    };
                    orig = hit.pos.add(hit.normal.scale(0.003));
                    specular_bounce = true;
                }
                Material::GlossyMetal { albedo, roughness, metallic } => {
                    let direct = self.shade_direct(&hit, dir, high_quality, rng);
                    accum = accum.add(throughput.mul(direct).scale(1.0 - metallic));
                    throughput = throughput.mul(albedo).scale(metallic);
                    let refl = dir.reflect(hit.normal).normalize();
                    dir = if high_quality {
                        jitter_cone(refl, roughness, rng)
                    } else {
                        refl
                    };
                    orig = hit.pos.add(hit.normal.scale(0.003));
                    specular_bounce = true;
                }
                Material::Glass { tint, ior } => {
                    // Beer-Lambert subtle crystal tint absorption along interior travel path
                    if !hit.front_face {
                        let absorb = Vec3::new(
                            (1.0 - 0.14 * hit.t).max(0.55),
                            (1.0 - 0.04 * hit.t).max(0.75),
                            (1.0 - 0.02 * hit.t).max(0.82),
                        );
                        throughput = throughput.mul(absorb);
                    } else {
                        throughput = throughput.mul(tint);
                    }

                    let eta = if hit.front_face { 1.0 / ior } else { ior };
                    let cos_i = (-dir.dot(hit.normal)).clamp(0.0, 1.0);
                    let r0 = ((1.0 - ior) / (1.0 + ior)) * ((1.0 - ior) / (1.0 + ior));
                    // Schlick requires the larger angle cosine (air side) when exiting dense medium (`n1 > n2`).
                    let kr = if hit.front_face {
                        schlick_fresnel(cos_i, r0)
                    } else {
                        let sin2_t = eta * eta * (1.0 - cos_i * cos_i);
                        if sin2_t >= 1.0 {
                            1.0
                        } else {
                            let cos_t = crate::math::sqrt_f32((1.0 - sin2_t).max(0.0));
                            schlick_fresnel(cos_t, r0)
                        }
                    };

                    let choose_refl = if high_quality {
                        rng.next_f32() < kr
                    } else {
                        kr > 0.34
                    };
                    if choose_refl {
                        orig = hit.pos.add(hit.normal.scale(0.003));
                        dir = dir.reflect(hit.normal).normalize();
                    } else if let Some(refr) = dir.refract(hit.normal, eta) {
                        orig = hit.pos.sub(hit.normal.scale(0.003));
                        dir = refr.normalize();
                        if glass_bonus > 0 {
                            glass_bonus -= 1;
                            specular_bounce = true;
                            continue;
                        }
                    } else {
                        orig = hit.pos.add(hit.normal.scale(0.003));
                        dir = dir.reflect(hit.normal).normalize();
                    }
                    specular_bounce = true;
                }
            }
            depth += 1;
        }
        accum
    }

    fn mirror_highlight(&self, hit: &Hit, view_dir: Vec3) -> Vec3 {
        let (_, _, _, _, light_c) = self.palette_cache;
        let l_dir = self.light_pos.sub(hit.pos).normalize();
        let half_v = l_dir.sub(view_dir).normalize();
        let s = hit.normal.dot(half_v).max(0.0);
        let s4 = s * s * s * s;
        let s32 = s4 * s4 * s4;
        light_c.scale(s32 * 0.8)
    }
}
