//! Viewport-culled scrolling 2D `TileMap` renderer over a GS tileset texture.

use ps2_formats::Rgba32;
use ps2_hal::gif::GifPacket;

use crate::texture::TextureInfo;
use crate::ui::UiContext;

/// Zero-allocation scrolling tilemap referencing caller-owned `u16` tile IDs (`0` = empty/skip, `1..` 1-based tileset index).
#[derive(Clone, Copy, Debug)]
pub struct TileMap<'a> {
    pub width_tiles: u16,
    pub height_tiles: u16,
    pub tile_w: u16,
    pub tile_h: u16,
    pub tileset_cols: u16,
    pub tiles: &'a [u16],
}

impl<'a> TileMap<'a> {
    pub const fn new(
        width_tiles: u16,
        height_tiles: u16,
        tile_w: u16,
        tile_h: u16,
        tileset_cols: u16,
        tiles: &'a [u16],
    ) -> Self {
        Self {
            width_tiles,
            height_tiles,
            tile_w,
            tile_h,
            tileset_cols,
            tiles,
        }
    }

    /// Computes inclusive `[col_start, row_start, col_end, row_end)` tile index bounds visible inside `(cam_x, cam_y, view_w, view_h)`.
    pub fn visible_bounds(&self, cam_x: f32, cam_y: f32, view_w: f32, view_h: f32) -> (u16, u16, u16, u16) {
        if self.tile_w == 0 || self.tile_h == 0 || view_w <= 0.0 || view_h <= 0.0 {
            return (0, 0, 0, 0);
        }
        let tw = f32::from(self.tile_w);
        let th = f32::from(self.tile_h);
        let max_c = i32::from(self.width_tiles);
        let max_r = i32::from(self.height_tiles);
        let c0 = ((cam_x / tw) as i32).clamp(0, max_c) as u16;
        let r0 = ((cam_y / th) as i32).clamp(0, max_r) as u16;
        let c1 = ((((cam_x + view_w) / tw) + 0.9999) as i32).clamp(0, max_c) as u16;
        let r1 = ((((cam_y + view_h) / th) + 0.9999) as i32).clamp(0, max_r) as u16;
        (c0, r0, c1, r1)
    }

    /// Computes `[u0, v0, u1, v1]` texel rectangle for tile ID (`0` returns `None`).
    #[inline]
    pub const fn tile_uv(&self, tile_id: u16) -> Option<[u16; 4]> {
        if tile_id == 0 || self.tileset_cols == 0 {
            return None;
        }
        let idx = tile_id - 1;
        let col = idx % self.tileset_cols;
        let row = idx / self.tileset_cols;
        let u0 = match col.checked_mul(self.tile_w) {
            Some(v) => v,
            None => return None,
        };
        let v0 = match row.checked_mul(self.tile_h) {
            Some(v) => v,
            None => return None,
        };
        let u1 = match u0.checked_add(self.tile_w) {
            Some(v) => v,
            None => return None,
        };
        let v1 = match v0.checked_add(self.tile_h) {
            Some(v) => v,
            None => return None,
        };
        Some([u0, v0, u1, v1])
    }

    /// Emits GS Sprite quads strictly for non-zero visible tiles inside the camera viewport,
    /// returning the count of emitted sprites.
    #[allow(clippy::too_many_arguments)]
    pub fn emit_visible<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        ui: &UiContext,
        tex: &TextureInfo,
        cam_x: f32,
        cam_y: f32,
        view_w: f32,
        view_h: f32,
        tint: Rgba32,
        mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
    ) -> usize {
        use crate::sprite::{emit_sprite_quad_cached, GsSpriteBatchCache, SpriteParams};
        use ps2_hal::gs_regs::{GsReg, GsTestConfig};

        let (c0, r0, c1, r1) = self.visible_bounds(cam_x, cam_y, view_w, view_h);
        if c0 >= c1 || r0 >= r1 {
            return 0;
        }
        let tw = f32::from(self.tile_w);
        let th = f32::from(self.tile_h);
        let mut emitted = 0usize;
        let mut cache = GsSpriteBatchCache::new();

        for row in r0..r1 {
            let row_off = usize::from(row) * usize::from(self.width_tiles);
            for col in c0..c1 {
                let idx = row_off + usize::from(col);
                let Some(&tile_id) = self.tiles.get(idx) else {
                    continue;
                };
                let Some([u0, v0, u1, v1]) = self.tile_uv(tile_id) else {
                    continue;
                };
                let sx = (f32::from(col) * tw) - cam_x;
                let sy = (f32::from(row) * th) - cam_y;
                emit_sprite_quad_cached(
                    pkt,
                    ui,
                    tex,
                    SpriteParams::at(sx, sy)
                        .size(tw, th)
                        .uv(u0, v0, u1, v1)
                        .tint(tint),
                    &mut cache,
                    &mut flush_if_needed,
                );
                emitted += 1;
            }
        }
        if cache.is_active() {
            if pkt.remaining() < 2 {
                flush_if_needed(pkt);
            }
            let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
        }
        emitted
    }
}
