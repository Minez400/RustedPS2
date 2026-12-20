//! Adaptive live + progressive Monte Carlo path tracer (`256x180` -> GS `640x448`).

use ps2::hw::timer::{read_t1_raw, start_t1};
use ps2::raw::formats::Align16;
use ps2::system::TimerClock;

use crate::math::{aces_filmic, clamp_vec, cos_f32, r2_sample, sin_f32, sqrt_f32, FastRng, Vec3};
use crate::scene::{RoomScene, ROOM_MAX_X, ROOM_MAX_Y, ROOM_MAX_Z, ROOM_MIN_X, ROOM_MIN_Y, ROOM_MIN_Z};

pub const FB_W: usize = 256;
pub const FB_H: usize = 180;
pub const PIXEL_COUNT: usize = FB_W * FB_H;

const COPRIME_ROW_STEP: usize = 37; // gcd(37, 180) = 1: full screen interleaved permutation
const FRAME_BUDGET_TICKS: u16 = 4_500; // ~7.8 ms at BusClkDiv256 -> keeps loop locked at 60 FPS
const MAX_ROWS_PER_FRAME: usize = 10;

#[derive(Clone, Copy)]
pub struct OrbitCamera {
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub fov_tan: f32,
}

impl OrbitCamera {
    pub const DEFAULT: Self = Self {
        yaw: 0.0,
        pitch: 0.07,
        dist: 2.28,
        fov_tan: 0.58,
    };

    #[inline]
    fn basis(&self) -> (Vec3, Vec3, Vec3, Vec3) {
        let target = Vec3::new(0.0, 0.90, -0.35);
        let cp = cos_f32(self.pitch);
        let sp = sin_f32(self.pitch);
        let cy = cos_f32(self.yaw);
        let sy = sin_f32(self.yaw);

        let raw_pos = Vec3::new(
            target.x + self.dist * cp * sy,
            target.y + self.dist * sp,
            target.z + self.dist * cp * cy,
        );
        let mut pos = Vec3::new(
            raw_pos.x.clamp(ROOM_MIN_X + 0.16, ROOM_MAX_X - 0.16),
            raw_pos.y.clamp(ROOM_MIN_Y + 0.18, ROOM_MAX_Y - 0.18),
            raw_pos.z.clamp(ROOM_MIN_Z + 0.30, ROOM_MAX_Z - 0.16),
        );
        // Keep the camera outside the front-right plinth (`boxes[1]` = [0.45..0.95, 0.0..0.34, 0.32..0.82]).
        if pos.x >= 0.39 && pos.x <= 1.01 && pos.z >= 0.26 && pos.z <= 0.88 && pos.y < 0.42 {
            pos.y = 0.42;
        }

        let forward = target.sub(pos).normalize();
        let world_up = Vec3::new(0.0, 1.0, 0.0);
        let right = forward.cross(world_up).normalize();
        let up = right.cross(forward).normalize();
        (pos, forward, right, up)
    }
}

pub struct ProgressiveRenderer {
    pub rgba: Align16<[u8; PIXEL_COUNT * 4]>,
    accum: [[f32; 3]; PIXEL_COUNT],
    pub samples: u32,
    cur_y: usize,
    rows_in_pass: usize,
    rng: FastRng,
}

impl ProgressiveRenderer {
    pub const fn new() -> Self {
        Self {
            rgba: Align16::new([0; PIXEL_COUNT * 4]),
            accum: [[0.0; 3]; PIXEL_COUNT],
            samples: 0,
            cur_y: 0,
            rows_in_pass: 0,
            rng: FastRng::from_seed(0x51A7_1337),
        }
    }

    pub fn reset(&mut self) {
        self.samples = 0;
        self.cur_y = 0;
        self.rows_in_pass = 0;
    }

    /// Interactive `64x45` (4x4 block fill = 2,880 rays) pass for smooth 60 FPS camera/light control.
    pub fn render_live_preview(&mut self, scene: &RoomScene, cam: &OrbitCamera) {
        let (eye, forward, right, up) = cam.basis();
        let aspect = (FB_W as f32) / (FB_H as f32);
        let half_h = cam.fov_tan;
        let half_w = half_h * aspect;
        let inv_w = 2.0 / (FB_W as f32);
        let inv_h = 2.0 / (FB_H as f32);

        self.reset();
        let pixels = self.rgba.get_mut();

        let mut y = 0usize;
        while y < FB_H {
            let ny = (1.0 - ((y as f32) + 2.0) * inv_h) * half_h;
            let row_dir = forward.add(up.scale(ny));

            let mut x = 0usize;
            while x < FB_W {
                let nx = (((x as f32) + 2.0) * inv_w - 1.0) * half_w;
                let dir = row_dir.add(right.scale(nx)).normalize();
                let col = scene.trace_ray(eye, dir, false, &mut self.rng);
                let px = tonemap_gs_rgba(col);

                let mut dy = 0usize;
                while dy < 4 {
                    let row_off = ((y + dy) * FB_W + x) * 4;
                    pixels[row_off..row_off + 4].copy_from_slice(&px);
                    pixels[row_off + 4..row_off + 8].copy_from_slice(&px);
                    pixels[row_off + 8..row_off + 12].copy_from_slice(&px);
                    pixels[row_off + 12..row_off + 16].copy_from_slice(&px);
                    dy += 1;
                }
                x += 4;
            }
            y += 4;
        }
    }

    /// Refines `256x180` rows in coprime order under an adaptive ~9.5ms EE `Timer1` budget for 60 FPS.
    pub fn step_progressive(&mut self, scene: &RoomScene, cam: &OrbitCamera) {
        start_t1(TimerClock::BusClkDiv256);
        let t0 = read_t1_raw();

        let (eye, forward, right, up) = cam.basis();
        let aspect = (FB_W as f32) / (FB_H as f32);
        let half_h = cam.fov_tan;
        let half_w = half_h * aspect;
        let inv_w = 2.0 / (FB_W as f32);
        let inv_h = 2.0 / (FB_H as f32);

        let mut rows_done = 0usize;
        while rows_done < MAX_ROWS_PER_FRAME {
            let y = self.cur_y;
            let pass = self.samples;
            let blend_new = 1.0 / ((pass + 1) as f32);
            let blend_old = 1.0 - blend_new;
            let (r2x, r2y) = r2_sample(pass);

            let jy = if pass == 0 { 0.5 } else { r2y };
            let ny = (1.0 - ((y as f32) + jy) * inv_h) * half_h;
            let row_dir = forward.add(up.scale(ny));

            let row_base = y * FB_W;
            let pixels = self.rgba.get_mut();
            let mut x = 0usize;
            while x < FB_W {
                let jx = if pass == 0 {
                    0.5
                } else {
                    (r2x + (x as f32) * 0.381_966).fract_local()
                };
                let nx = (((x as f32) + jx) * inv_w - 1.0) * half_w;
                let dir = row_dir.add(right.scale(nx)).normalize();

                // Firefly clamp prevents rare single-sample spikes from polluting the accumulation.
                let sample = clamp_vec(scene.trace_ray(eye, dir, true, &mut self.rng), 4.5);

                let idx = row_base + x;
                let out_col = if pass == 0 {
                    self.accum[idx] = [sample.x, sample.y, sample.z];
                    sample
                } else {
                    let prev = self.accum[idx];
                    let avg = Vec3::new(
                        prev[0] * blend_old + sample.x * blend_new,
                        prev[1] * blend_old + sample.y * blend_new,
                        prev[2] * blend_old + sample.z * blend_new,
                    );
                    self.accum[idx] = [avg.x, avg.y, avg.z];
                    avg
                };

                let px = tonemap_gs_rgba(out_col);
                let off = idx * 4;
                pixels[off..off + 4].copy_from_slice(&px);
                x += 1;
            }

            self.cur_y = (self.cur_y + COPRIME_ROW_STEP) % FB_H;
            self.rows_in_pass += 1;
            if self.rows_in_pass >= FB_H {
                self.rows_in_pass = 0;
                self.samples = self.samples.saturating_add(1);
            }
            rows_done += 1;

            if rows_done >= 2 && read_t1_raw().wrapping_sub(t0) >= FRAME_BUDGET_TICKS {
                break;
            }
        }
    }
}

trait FractF32 {
    fn fract_local(self) -> f32;
}

impl FractF32 for f32 {
    #[inline(always)]
    fn fract_local(self) -> f32 {
        self - (self as i32) as f32
    }
}

/// ACES Filmic tone mapping + gamma-2.0 (`sqrt`) into PlayStation 2 GS `PSMCT32` (`a = 0x80`).
#[inline(always)]
fn tonemap_gs_rgba(c: Vec3) -> [u8; 4] {
    let mapped = aces_filmic(c.scale(1.12));
    [
        (sqrt_f32(mapped.x) * 255.0).clamp(0.0, 255.0) as u8,
        (sqrt_f32(mapped.y) * 255.0).clamp(0.0, 255.0) as u8,
        (sqrt_f32(mapped.z) * 255.0).clamp(0.0, 255.0) as u8,
        0x80,
    ]
}
