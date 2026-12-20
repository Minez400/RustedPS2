//! Zero-allocation `#![no_std]` sprite sheet grid mapper and frame animation controller.

use crate::texture::TextureHandle;

/// Grid-based UV region mapper over a loaded atlas [`TextureHandle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteSheet {
    pub tex: TextureHandle,
    pub cell_w: u16,
    pub cell_h: u16,
    pub cols: u16,
    pub rows: u16,
    pub origin_u: u16,
    pub origin_v: u16,
}

impl SpriteSheet {
    #[inline]
    pub const fn grid(tex: TextureHandle, cell_w: u16, cell_h: u16, cols: u16, rows: u16) -> Self {
        Self {
            tex,
            cell_w,
            cell_h,
            cols: if cols == 0 { 1 } else { cols },
            rows: if rows == 0 { 1 } else { rows },
            origin_u: 0,
            origin_v: 0,
        }
    }

    #[inline]
    pub const fn with_origin(mut self, origin_u: u16, origin_v: u16) -> Self {
        self.origin_u = origin_u;
        self.origin_v = origin_v;
        self
    }

    #[inline]
    pub const fn frame_count(&self) -> u16 {
        self.cols.saturating_mul(self.rows)
    }

    /// Returns `[u0, v0, u1, v1]` for 0-based `frame` index in row-major order.
    #[inline]
    pub const fn uv_rect(&self, frame: u16) -> [u16; 4] {
        let total = self.frame_count();
        let idx = if total == 0 { 0 } else { frame % total };
        let col = idx % self.cols;
        let row = idx / self.cols;
        let u0 = self.origin_u.saturating_add(col.saturating_mul(self.cell_w));
        let v0 = self.origin_v.saturating_add(row.saturating_mul(self.cell_h));
        [u0, v0, u0.saturating_add(self.cell_w), v0.saturating_add(self.cell_h)]
    }
}

/// Deterministic frame-rate-independent sprite animation state (`#![no_std]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteAnim {
    start: u16,
    count: u16,
    fps: f32,
    looping: bool,
    timer: f32,
    finished: bool,
}

impl SpriteAnim {
    #[inline]
    pub const fn new(start: u16, count: u16, fps: f32, looping: bool) -> Self {
        Self {
            start,
            count: if count == 0 { 1 } else { count },
            fps: if fps > 0.0 && fps < 1.0e9 { fps } else { 1.0 },
            looping,
            timer: 0.0,
            finished: false,
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.timer = 0.0;
        self.finished = false;
    }

    #[inline]
    pub const fn is_finished(&self) -> bool {
        self.finished
    }

    #[inline]
    pub fn current_frame(&self) -> u16 {
        let step = (self.timer * self.fps) as u16;
        let offset = if self.looping {
            step % self.count
        } else if step >= self.count {
            self.count - 1
        } else {
            step
        };
        self.start.saturating_add(offset)
    }

    /// Advances animation by `dt` seconds and returns the active frame index.
    pub fn step(&mut self, dt: f32) -> u16 {
        if dt.is_finite() && dt > 0.0 && !self.finished {
            self.timer += dt;
            let duration = (self.count as f32) / self.fps;
            if self.looping {
                if duration > 0.0 && self.timer >= duration {
                    self.timer %= duration;
                }
            } else if self.timer >= duration {
                self.timer = duration;
                self.finished = true;
            }
        }
        self.current_frame()
    }
}
