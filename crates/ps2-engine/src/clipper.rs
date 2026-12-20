//! Zero-allocation `#![no_std]` clip-space Sutherland-Hodgman polygon clipper for GS guard-band & near-plane safety.

use ps2_vu::math::Vec4;

const MIN_CLIP_W: f32 = 0.05;
/// Keeps projected screen span comfortably below PS2 GS's 2048-pixel single-primitive limit even at 1080i (`960px` wide).
const GUARD_BAND_SCALE: f32 = 1.75;

trait ClipVertex: Copy {
    const ZERO: Self;
    fn clip_pos(self) -> Vec4;
    fn lerp_vert(a: Self, b: Self, t: f32) -> Self;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipVert {
    pub clip: Vec4,
    pub uv: [f32; 2],
}

impl ClipVert {
    pub const ZERO: Self = Self {
        clip: Vec4::ZERO,
        uv: [0.0, 0.0],
    };
}

impl ClipVertex for ClipVert {
    const ZERO: Self = Self::ZERO;

    #[inline]
    fn clip_pos(self) -> Vec4 {
        self.clip
    }

    #[inline]
    fn lerp_vert(a: Self, b: Self, t: f32) -> Self {
        Self {
            clip: Vec4::new(
                a.clip.x + (b.clip.x - a.clip.x) * t,
                a.clip.y + (b.clip.y - a.clip.y) * t,
                a.clip.z + (b.clip.z - a.clip.z) * t,
                a.clip.w + (b.clip.w - a.clip.w) * t,
            ),
            uv: [
                a.uv[0] + (b.uv[0] - a.uv[0]) * t,
                a.uv[1] + (b.uv[1] - a.uv[1]) * t,
            ],
        }
    }
}

/// Clip-space vertex with per-vertex RGBA color for Gouraud-interpolated point-light clipping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColoredClipVert {
    pub clip: Vec4,
    pub uv: [f32; 2],
    pub rgba: [f32; 4],
}

impl ColoredClipVert {
    pub const ZERO: Self = Self {
        clip: Vec4::ZERO,
        uv: [0.0, 0.0],
        rgba: [255.0, 255.0, 255.0, 128.0],
    };
}

impl ClipVertex for ColoredClipVert {
    const ZERO: Self = Self::ZERO;

    #[inline]
    fn clip_pos(self) -> Vec4 {
        self.clip
    }

    #[inline]
    fn lerp_vert(a: Self, b: Self, t: f32) -> Self {
        Self {
            clip: Vec4::new(
                a.clip.x + (b.clip.x - a.clip.x) * t,
                a.clip.y + (b.clip.y - a.clip.y) * t,
                a.clip.z + (b.clip.z - a.clip.z) * t,
                a.clip.w + (b.clip.w - a.clip.w) * t,
            ),
            uv: [
                a.uv[0] + (b.uv[0] - a.uv[0]) * t,
                a.uv[1] + (b.uv[1] - a.uv[1]) * t,
            ],
            rgba: [
                a.rgba[0] + (b.rgba[0] - a.rgba[0]) * t,
                a.rgba[1] + (b.rgba[1] - a.rgba[1]) * t,
                a.rgba[2] + (b.rgba[2] - a.rgba[2]) * t,
                a.rgba[3] + (b.rgba[3] - a.rgba[3]) * t,
            ],
        }
    }
}

#[derive(Clone, Copy)]
enum ClipPlane {
    MinW,
    Near,
    Far,
    GuardPosX,
    GuardNegX,
    GuardPosY,
    GuardNegY,
}

impl ClipPlane {
    const ALL: [Self; 7] = [
        Self::MinW,
        Self::Near,
        Self::Far,
        Self::GuardPosX,
        Self::GuardNegX,
        Self::GuardPosY,
        Self::GuardNegY,
    ];

    #[inline]
    fn distance(self, c: Vec4) -> f32 {
        match self {
            Self::MinW => c.w - MIN_CLIP_W,
            Self::Near => c.z + c.w,
            Self::Far => c.w - c.z,
            Self::GuardPosX => GUARD_BAND_SCALE * c.w - c.x,
            Self::GuardNegX => GUARD_BAND_SCALE * c.w + c.x,
            Self::GuardPosY => GUARD_BAND_SCALE * c.w - c.y,
            Self::GuardNegY => GUARD_BAND_SCALE * c.w + c.y,
        }
    }
}

#[inline]
const fn abs_f32(x: f32) -> f32 {
    if x < 0.0 {
        -x
    } else {
        x
    }
}

#[inline]
fn verts_inside_guard_band<V: ClipVertex>(tri: [V; 3]) -> bool {
    let mut i = 0;
    while i < 3 {
        let c = tri[i].clip_pos();
        let gw = GUARD_BAND_SCALE * c.w;
        if c.w < MIN_CLIP_W
            || (c.z + c.w) < 0.0
            || (c.w - c.z) < 0.0
            || abs_f32(c.x) > gw
            || abs_f32(c.y) > gw
        {
            return false;
        }
        i += 1;
    }
    true
}

fn clip_polygon_against_plane<V: ClipVertex>(
    input: &[V],
    out: &mut [V; 12],
    plane: ClipPlane,
) -> usize {
    if input.len() < 3 {
        return 0;
    }
    let mut out_len = 0usize;
    let mut prev = input[input.len() - 1];
    let mut prev_d = plane.distance(prev.clip_pos());

    for &curr in input {
        let curr_d = plane.distance(curr.clip_pos());
        let prev_in = prev_d >= 0.0;
        let curr_in = curr_d >= 0.0;

        if prev_in != curr_in {
            let denom = prev_d - curr_d;
            let t = if abs_f32(denom) > 1e-6 {
                (prev_d / denom).clamp(0.0, 1.0)
            } else {
                0.5
            };
            if out_len < out.len() {
                out[out_len] = V::lerp_vert(prev, curr, t);
                out_len += 1;
            }
        }
        if curr_in && out_len < out.len() {
            out[out_len] = curr;
            out_len += 1;
        }
        prev = curr;
        prev_d = curr_d;
    }
    out_len
}

fn clip_tri_generic<V: ClipVertex>(tri: [V; 3], out: &mut [V; 9]) -> usize {
    if verts_inside_guard_band(tri) {
        out[0] = tri[0];
        out[1] = tri[1];
        out[2] = tri[2];
        return 3;
    }

    let mut buf_a = [V::ZERO; 12];
    let mut buf_b = [V::ZERO; 12];
    buf_a[0] = tri[0];
    buf_a[1] = tri[1];
    buf_a[2] = tri[2];
    let mut len = 3usize;

    for plane in ClipPlane::ALL {
        len = clip_polygon_against_plane(&buf_a[..len], &mut buf_b, plane);
        if len < 3 {
            return 0;
        }
        buf_a[..len].copy_from_slice(&buf_b[..len]);
    }

    let copy_len = len.min(out.len());
    out[..copy_len].copy_from_slice(&buf_a[..copy_len]);
    copy_len
}

/// Returns `true` when all 3 vertices lie inside near/far and GS guard-band bounds (no clipping needed).
#[inline]
pub fn tri_inside_guard_band(tri: [ClipVert; 3]) -> bool {
    verts_inside_guard_band(tri)
}

/// Clips a single triangle in homogeneous clip space against near/far planes and GS 12.4 guard band.
/// Returns the convex fan vertex count (`0` or `>= 3`, up to `9`) stored in `out`.
pub fn clip_triangle_near_and_guard(tri: [ClipVert; 3], out: &mut [ClipVert; 9]) -> usize {
    clip_tri_generic(tri, out)
}

/// Clips a per-vertex colored triangle against near/far and GS guard-band planes.
pub fn clip_colored_triangle_near_and_guard(
    tri: [ColoredClipVert; 3],
    out: &mut [ColoredClipVert; 9],
) -> usize {
    clip_tri_generic(tri, out)
}
