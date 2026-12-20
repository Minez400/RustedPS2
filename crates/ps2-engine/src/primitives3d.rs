//! Zero-allocation procedural 3D primitives (`Cube`, `Plane`, `Cylinder`, `Sphere`).

use core::f32::consts::{PI, TAU};

use ps2_vu::trig::{cos_f32, sin_f32};

use crate::world_renderer::{CUBE_FACES, QUAD_UVS};

/// Built-in procedural geometry primitive rendered by [`crate::world_renderer`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrimitiveKind {
    /// Unit cube `[-1, 1]^3` (`12` triangles).
    #[default]
    Cube,
    /// Horizontal plane `[-1, 1]` on XZ at `y = 0` facing `+Y` (`2` triangles).
    Plane,
    /// Vertical cylinder of radius `1.0`, `y in [-1, 1]` with top & bottom caps.
    Cylinder { segments: u8 },
    /// Unit UV sphere of radius `1.0`.
    Sphere { stacks: u8, slices: u8 },
}

impl PrimitiveKind {
    pub const DEFAULT_CYLINDER: Self = Self::Cylinder { segments: 12 };
    pub const DEFAULT_SPHERE: Self = Self::Sphere {
        stacks: 6,
        slices: 10,
    };

    /// Base local-space bounding sphere radius before entity `scale_xyz`.
    #[inline]
    pub const fn base_radius(self) -> f32 {
        match self {
            Self::Cube => 1.75,
            Self::Plane => 1.42,
            Self::Cylinder { .. } => 1.42,
            Self::Sphere { .. } => 1.02,
        }
    }
}

/// Emits every local-space triangle `(verts, face_normal, uvs)` of `kind` without heap allocation.
pub fn for_each_primitive_tri<F>(kind: PrimitiveKind, mut emit: F)
where
    F: FnMut([[f32; 3]; 3], [f32; 3], [[f32; 2]; 3]),
{
    match kind {
        PrimitiveKind::Cube => emit_cube(&mut emit),
        PrimitiveKind::Plane => emit_plane(&mut emit),
        PrimitiveKind::Cylinder { segments } => emit_cylinder(segments, &mut emit),
        PrimitiveKind::Sphere { stacks, slices } => emit_sphere(stacks, slices, &mut emit),
    }
}

fn emit_cube(emit: &mut impl FnMut([[f32; 3]; 3], [f32; 3], [[f32; 2]; 3])) {
    let mut f = 0;
    while f < CUBE_FACES.len() {
        let face = CUBE_FACES[f];
        let v = face.verts;
        emit([v[0], v[1], v[2]], face.normal, [QUAD_UVS[0], QUAD_UVS[1], QUAD_UVS[2]]);
        emit([v[0], v[2], v[3]], face.normal, [QUAD_UVS[0], QUAD_UVS[2], QUAD_UVS[3]]);
        f += 1;
    }
}

fn emit_plane(emit: &mut impl FnMut([[f32; 3]; 3], [f32; 3], [[f32; 2]; 3])) {
    let v0 = [-1.0, 0.0, 1.0];
    let v1 = [1.0, 0.0, 1.0];
    let v2 = [1.0, 0.0, -1.0];
    let v3 = [-1.0, 0.0, -1.0];
    let n = [0.0, 1.0, 0.0];
    emit([v0, v1, v2], n, [QUAD_UVS[0], QUAD_UVS[1], QUAD_UVS[2]]);
    emit([v0, v2, v3], n, [QUAD_UVS[0], QUAD_UVS[2], QUAD_UVS[3]]);
}

fn emit_cylinder(segments: u8, emit: &mut impl FnMut([[f32; 3]; 3], [f32; 3], [[f32; 2]; 3])) {
    let segs = segments.clamp(6, 24) as usize;
    let step = TAU / (segs as f32);
    let inv_segs = 1.0 / (segs as f32);

    // Precompute ring sin/cos once instead of 6× trig calls per segment.
    let mut cos_r = [0.0f32; 25];
    let mut sin_r = [0.0f32; 25];
    let mut k = 0;
    while k <= segs {
        let a = (k as f32) * step;
        cos_r[k] = cos_f32(a);
        sin_r[k] = sin_f32(a);
        k += 1;
    }

    let mut i = 0;
    while i < segs {
        let c0 = cos_r[i];
        let s0 = sin_r[i];
        let c1 = cos_r[i + 1];
        let s1 = sin_r[i + 1];
        // Mid-face unit normal approximated from chord midpoint (exact on regular polygon).
        let nx = c0 + c1;
        let nz = s0 + s1;
        let inv_n = ps2_vu::trig::rsqrt_f32(nx * nx + nz * nz);
        let side_n = [nx * inv_n, 0.0, nz * inv_n];

        let b0 = [c0, -1.0, s0];
        let b1 = [c1, -1.0, s1];
        let t0 = [c0, 1.0, s0];
        let t1 = [c1, 1.0, s1];
        let u0 = 1.0 - (i as f32) * inv_segs;
        let u1 = 1.0 - ((i + 1) as f32) * inv_segs;

        emit([b0, t0, t1], side_n, [[u0, 1.0], [u0, 0.0], [u1, 0.0]]);
        emit([b0, t1, b1], side_n, [[u0, 1.0], [u1, 0.0], [u1, 1.0]]);
        emit(
            [[0.0, 1.0, 0.0], t1, t0],
            [0.0, 1.0, 0.0],
            [[0.5, 0.5], [0.5 + 0.5 * c1, 0.5 + 0.5 * s1], [0.5 + 0.5 * c0, 0.5 + 0.5 * s0]],
        );
        emit(
            [[0.0, -1.0, 0.0], b0, b1],
            [0.0, -1.0, 0.0],
            [[0.5, 0.5], [0.5 + 0.5 * c0, 0.5 + 0.5 * s0], [0.5 + 0.5 * c1, 0.5 + 0.5 * s1]],
        );
        i += 1;
    }
}

fn emit_sphere(
    stacks: u8,
    slices: u8,
    emit: &mut impl FnMut([[f32; 3]; 3], [f32; 3], [[f32; 2]; 3]),
) {
    let st = stacks.clamp(4, 12) as usize;
    let sl = slices.clamp(6, 16) as usize;
    let inv_st = 1.0 / (st as f32);
    let inv_sl = 1.0 / (sl as f32);

    // Precompute latitude & longitude trig tables once (reduces ~1200 trig calls/sphere to ~30).
    let mut cos_lat = [0.0f32; 13];
    let mut sin_lat = [0.0f32; 13];
    let mut cos_lat_m = [0.0f32; 12];
    let mut sin_lat_m = [0.0f32; 12];
    let mut i = 0;
    while i <= st {
        let lat = -0.5 * PI + (i as f32) * inv_st * PI;
        cos_lat[i] = cos_f32(lat);
        sin_lat[i] = sin_f32(lat);
        if i < st {
            let lat_m = -0.5 * PI + ((i as f32) + 0.5) * inv_st * PI;
            cos_lat_m[i] = cos_f32(lat_m);
            sin_lat_m[i] = sin_f32(lat_m);
        }
        i += 1;
    }

    let mut cos_lon = [0.0f32; 17];
    let mut sin_lon = [0.0f32; 17];
    let mut cos_lon_m = [0.0f32; 16];
    let mut sin_lon_m = [0.0f32; 16];
    let mut j = 0;
    while j <= sl {
        let lon = (j as f32) * inv_sl * TAU;
        cos_lon[j] = cos_f32(lon);
        sin_lon[j] = sin_f32(lon);
        if j < sl {
            let lon_m = ((j as f32) + 0.5) * inv_sl * TAU;
            cos_lon_m[j] = cos_f32(lon_m);
            sin_lon_m[j] = sin_f32(lon_m);
        }
        j += 1;
    }

    let mut row = 0;
    while row < st {
        let v0 = (row as f32) * inv_st;
        let v1 = ((row + 1) as f32) * inv_st;
        let cl0 = cos_lat[row];
        let sl0 = sin_lat[row];
        let cl1 = cos_lat[row + 1];
        let sl1 = sin_lat[row + 1];
        let clm = cos_lat_m[row];
        let slm = sin_lat_m[row];

        let mut col = 0;
        while col < sl {
            let u0 = (col as f32) * inv_sl;
            let u1 = ((col + 1) as f32) * inv_sl;
            let tu0 = 1.0 - u0;
            let tu1 = 1.0 - u1;

            let p00 = [cl0 * cos_lon[col], sl0, cl0 * sin_lon[col]];
            let p10 = [cl0 * cos_lon[col + 1], sl0, cl0 * sin_lon[col + 1]];
            let p01 = [cl1 * cos_lon[col], sl1, cl1 * sin_lon[col]];
            let p11 = [cl1 * cos_lon[col + 1], sl1, cl1 * sin_lon[col + 1]];
            let n = [clm * cos_lon_m[col], slm, clm * sin_lon_m[col]];

            if row > 0 {
                emit([p00, p01, p10], n, [[tu0, 1.0 - v0], [tu0, 1.0 - v1], [tu1, 1.0 - v0]]);
            }
            if row + 1 < st {
                emit([p10, p01, p11], n, [[tu1, 1.0 - v0], [tu0, 1.0 - v1], [tu1, 1.0 - v1]]);
            }
            col += 1;
        }
        row += 1;
    }
}
