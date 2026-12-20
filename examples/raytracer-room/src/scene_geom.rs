//! Geometry primitives, room theme palettes, and ray intersection helpers for [`crate::scene::RoomScene`].

use crate::math::{abs_f32, onb, FastRng, Vec3};

pub const ROOM_MIN_X: f32 = -1.5;
pub const ROOM_MAX_X: f32 = 1.5;
pub const ROOM_MIN_Y: f32 = 0.0;
pub const ROOM_MAX_Y: f32 = 2.4;
pub const ROOM_MIN_Z: f32 = -1.5;
pub const ROOM_MAX_Z: f32 = 2.1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoomTheme {
    CornellClassic,
    CyberNeon,
    SunsetStudio,
}

impl RoomTheme {
    pub const fn next(self) -> Self {
        match self {
            Self::CornellClassic => Self::CyberNeon,
            Self::CyberNeon => Self::SunsetStudio,
            Self::SunsetStudio => Self::CornellClassic,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::CornellClassic => "Cornell Classico",
            Self::CyberNeon => "Cyber Neon",
            Self::SunsetStudio => "Sunset Studio",
        }
    }

    #[inline]
    pub const fn palette(self) -> (Vec3, Vec3, Vec3, Vec3, Vec3) {
        match self {
            Self::CornellClassic => (
                Vec3::new(0.82, 0.12, 0.10), // left crimson
                Vec3::new(0.12, 0.74, 0.22), // right emerald
                Vec3::new(0.78, 0.75, 0.70), // back warm white
                Vec3::new(0.74, 0.71, 0.67), // base stone/plaster
                Vec3::new(1.00, 0.93, 0.82), // warm tungsten area light
            ),
            Self::CyberNeon => (
                Vec3::new(0.08, 0.76, 0.92), // left cyan
                Vec3::new(0.86, 0.14, 0.74), // right magenta
                Vec3::new(0.18, 0.22, 0.34), // deep slate back
                Vec3::new(0.16, 0.19, 0.27), // cool dark studio
                Vec3::new(0.92, 0.97, 1.00), // crisp ice light
            ),
            Self::SunsetStudio => (
                Vec3::new(0.88, 0.34, 0.16), // coral
                Vec3::new(0.22, 0.34, 0.84), // cobalt
                Vec3::new(0.75, 0.68, 0.62), // warm limestone
                Vec3::new(0.68, 0.61, 0.56), // studio floor/ceiling
                Vec3::new(1.00, 0.80, 0.50), // golden light
            ),
        }
    }
}

#[derive(Clone, Copy)]
pub enum Material {
    Diffuse { albedo: Vec3, gloss: f32 },
    Mirror { tint: Vec3, roughness: f32 },
    GlossyMetal { albedo: Vec3, roughness: f32, metallic: f32 },
    Glass { tint: Vec3, ior: f32 },
    Emissive(Vec3),
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub t: f32,
    pub pos: Vec3,
    pub normal: Vec3,
    pub mat: Material,
    pub front_face: bool,
}

#[derive(Clone, Copy)]
pub struct Sphere {
    pub center: Vec3,
    pub r_sq: f32,
    pub inv_r: f32,
    pub mat: Material,
}

impl Sphere {
    pub const fn new(center: Vec3, radius: f32, mat: Material) -> Self {
        Self {
            center,
            r_sq: radius * radius,
            inv_r: 1.0 / radius,
            mat,
        }
    }
}

#[derive(Clone, Copy)]
pub struct BoxObj {
    pub bmin: Vec3,
    pub bmax: Vec3,
    pub mat: Material,
}

#[inline]
pub fn jitter_cone(dir: Vec3, radius: f32, rng: &mut FastRng) -> Vec3 {
    let (t, b) = onb(dir);
    let jx = rng.signed_f32() * radius;
    let jy = rng.signed_f32() * radius;
    dir.add(t.scale(jx)).add(b.scale(jy)).normalize()
}

#[inline]
pub fn safe_inv_dir(dir: Vec3) -> Vec3 {
    Vec3::new(
        if abs_f32(dir.x) > 1e-6 { 1.0 / dir.x } else { 0.0 },
        if abs_f32(dir.y) > 1e-6 { 1.0 / dir.y } else { 0.0 },
        if abs_f32(dir.z) > 1e-6 { 1.0 / dir.z } else { 0.0 },
    )
}

#[inline]
pub fn intersect_aabb(
    orig: Vec3,
    inv_dir: Vec3,
    bmin: Vec3,
    bmax: Vec3,
    t_max: f32,
) -> Option<(f32, Vec3)> {
    let mut tmin = f32::NEG_INFINITY;
    let mut tmax = t_max;
    let mut enter_n = Vec3::ZERO;
    let mut exit_n = Vec3::ZERO;

    let axes = [
        (orig.x, inv_dir.x, bmin.x, bmax.x, Vec3::new(-1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
        (orig.y, inv_dir.y, bmin.y, bmax.y, Vec3::new(0.0, -1.0, 0.0), Vec3::new(0.0, 1.0, 0.0)),
        (orig.z, inv_dir.z, bmin.z, bmax.z, Vec3::new(0.0, 0.0, -1.0), Vec3::new(0.0, 0.0, 1.0)),
    ];

    for (o, inv, lo, hi, n_lo, n_hi) in axes {
        if inv == 0.0 {
            if o < lo || o > hi {
                return None;
            }
            continue;
        }
        let mut t0 = (lo - o) * inv;
        let mut t1 = (hi - o) * inv;
        let mut n_enter = n_lo;
        let mut n_exit = n_hi;
        if inv < 0.0 {
            core::mem::swap(&mut t0, &mut t1);
            core::mem::swap(&mut n_enter, &mut n_exit);
        }
        if t0 > tmin {
            tmin = t0;
            enter_n = n_enter;
        }
        if t1 < tmax {
            tmax = t1;
            exit_n = n_exit;
        }
        if tmax <= tmin {
            return None;
        }
    }

    if tmin > 0.002 && tmin < t_max {
        Some((tmin, enter_n))
    } else if tmax > 0.002 && tmax < t_max {
        Some((tmax, exit_n.scale(-1.0)))
    } else {
        None
    }
}

/// Fast branch-early AABB hit test for shadow rays (skips normal calculation).
#[inline]
pub fn intersect_aabb_any(orig: Vec3, inv_dir: Vec3, bmin: Vec3, bmax: Vec3, t_max: f32) -> bool {
    let mut tmin = 0.002f32;
    let mut tmax = t_max;
    for (o, inv, lo, hi) in [
        (orig.x, inv_dir.x, bmin.x, bmax.x),
        (orig.y, inv_dir.y, bmin.y, bmax.y),
        (orig.z, inv_dir.z, bmin.z, bmax.z),
    ] {
        if inv == 0.0 {
            if o < lo || o > hi {
                return false;
            }
            continue;
        }
        let mut t0 = (lo - o) * inv;
        let mut t1 = (hi - o) * inv;
        if inv < 0.0 {
            core::mem::swap(&mut t0, &mut t1);
        }
        if t0 > tmin {
            tmin = t0;
        }
        if t1 < tmax {
            tmax = t1;
        }
        if tmax <= tmin {
            return false;
        }
    }
    true
}
