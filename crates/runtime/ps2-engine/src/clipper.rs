//! Zero-allocation `#![no_std]` clip-space Sutherland-Hodgman polygon clipper for GS guard-band & near-plane safety.

use ps2_vu::math::Vec4;

const MIN_CLIP_W: f32 = 0.05;
const GUARD_BAND_SCALE: f32 = 2.5;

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

    #[inline]
    fn lerp(a: Self, b: Self, t: f32) -> Self {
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

#[derive(Clone, Copy)]
enum ClipPlane {
    MinW,
    Near,
    GuardPosX,
    GuardNegX,
    GuardPosY,
    GuardNegY,
}

impl ClipPlane {
    #[inline]
    fn distance(self, v: ClipVert) -> f32 {
        match self {
            Self::MinW => v.clip.w - MIN_CLIP_W,
            Self::Near => v.clip.z + v.clip.w,
            Self::GuardPosX => GUARD_BAND_SCALE * v.clip.w - v.clip.x,
            Self::GuardNegX => GUARD_BAND_SCALE * v.clip.w + v.clip.x,
            Self::GuardPosY => GUARD_BAND_SCALE * v.clip.w - v.clip.y,
            Self::GuardNegY => GUARD_BAND_SCALE * v.clip.w + v.clip.y,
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

fn clip_polygon_against_plane(input: &[ClipVert], out: &mut [ClipVert; 9], plane: ClipPlane) -> usize {
    if input.len() < 3 {
        return 0;
    }
    let mut out_len = 0usize;
    let mut prev = input[input.len() - 1];
    let mut prev_d = plane.distance(prev);

    for &curr in input {
        let curr_d = plane.distance(curr);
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
                out[out_len] = ClipVert::lerp(prev, curr, t);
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

/// Clips a single triangle in homogeneous clip space against the near plane and GS 12.4 guard band.
/// Returns the convex fan vertex count (`0` or `>= 3`, up to `9`) stored in `out`.
pub fn clip_triangle_near_and_guard(tri: [ClipVert; 3], out: &mut [ClipVert; 9]) -> usize {
    // Fast accept when all 3 vertices sit comfortably inside near + guard-band limits.
    let all_safe = tri.iter().all(|&v| {
        v.clip.w >= MIN_CLIP_W
            && (v.clip.z + v.clip.w) >= 0.0
            && abs_f32(v.clip.x) <= GUARD_BAND_SCALE * v.clip.w
            && abs_f32(v.clip.y) <= GUARD_BAND_SCALE * v.clip.w
    });
    if all_safe {
        out[0] = tri[0];
        out[1] = tri[1];
        out[2] = tri[2];
        return 3;
    }

    let mut buf_a = [ClipVert::ZERO; 9];
    let mut buf_b = [ClipVert::ZERO; 9];
    buf_a[0] = tri[0];
    buf_a[1] = tri[1];
    buf_a[2] = tri[2];
    let mut len = 3usize;

    const PLANES: [ClipPlane; 6] = [
        ClipPlane::MinW,
        ClipPlane::Near,
        ClipPlane::GuardPosX,
        ClipPlane::GuardNegX,
        ClipPlane::GuardPosY,
        ClipPlane::GuardNegY,
    ];

    for plane in PLANES {
        len = clip_polygon_against_plane(&buf_a[..len], &mut buf_b, plane);
        if len < 3 {
            return 0;
        }
        buf_a[..len].copy_from_slice(&buf_b[..len]);
    }

    out[..len].copy_from_slice(&buf_a[..len]);
    len
}
