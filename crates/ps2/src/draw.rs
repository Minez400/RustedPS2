//! High-level `Draw` 2D primitives, sprites, text effects, and tilemaps (`ps2::draw`).

use core::fmt::Arguments;

use ps2_engine::app::Ps2App;
use ps2_engine::custom_font::{FontHandle, TextAlign, TextStyle};
use ps2_engine::fmt_stack::format_stack;
use ps2_engine::ui::Rect;

use crate::api;
use crate::rt;

pub use ps2_engine::anim::{SpriteAnim, SpriteSheet};
pub use ps2_engine::draw2d::{Color, Draw2d, TransformedSprite};
pub use ps2_engine::sprite::{NineSliceRect, SpriteParams};
pub use ps2_engine::text_layout::{wrap_text_lines, TextEffect, WrappedLines};
pub use ps2_engine::texture::{TextureHandle, TextureInfo};
pub use ps2_engine::tilemap::TileMap;
pub use ps2_formats::Rgba32;
pub use ps2_gs::tex_regs::{BlendMode, TexFilter, TexFunction};

/// Typed texel sub-rectangle eliminating ambiguity between `[u0, v0, u1, v1]` bounds
/// and `[u, v, width, height]` atlas regions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UvRect {
    pub u0: u16,
    pub v0: u16,
    pub u1: u16,
    pub v1: u16,
}

impl UvRect {
    /// Constructs a UV region from explicit `[u0, v0, u1, v1]` texel bounds.
    #[inline]
    pub const fn from_bounds(u0: u16, v0: u16, u1: u16, v1: u16) -> Self {
        Self { u0, v0, u1, v1 }
    }

    /// Constructs a UV region from top-left `(u, v)` and `(width, height)` in texels.
    #[inline]
    pub const fn from_xywh(u: u16, v: u16, w: u16, h: u16) -> Self {
        Self {
            u0: u,
            v0: v,
            u1: u.saturating_add(w),
            v1: v.saturating_add(h),
        }
    }

    /// Returns `[u0, v0, u1, v1]` texel bounds expected by [`SpriteParams::uv_rect`].
    #[inline]
    pub const fn to_bounds(self) -> [u16; 4] {
        [self.u0, self.v0, self.u1, self.v1]
    }
}

/// Fluent sprite draw builder (`Sprite::new(tex).at(x, y).rotate(a).filter(TexFilter::Linear).draw()`).
#[derive(Clone, Copy, Debug)]
pub struct Sprite {
    tex: TextureHandle,
    params: SpriteParams,
    angle_rad: f32,
}

impl Sprite {
    #[inline]
    pub const fn new(tex: TextureHandle) -> Self {
        Self {
            tex,
            params: SpriteParams::at(0.0, 0.0),
            angle_rad: 0.0,
        }
    }

    /// Creates a sprite cropped to `[u0, v0, u1, v1]` texel bounds.
    #[inline]
    pub const fn region(tex: TextureHandle, uv_bounds: [u16; 4]) -> Self {
        let mut p = SpriteParams::at(0.0, 0.0);
        p.uv_rect = Some(uv_bounds);
        Self {
            tex,
            params: p,
            angle_rad: 0.0,
        }
    }

    /// Creates a sprite cropped to top-left `(u, v)` with `(width, height)` in texels.
    #[inline]
    pub const fn atlas_rect(tex: TextureHandle, u: u16, v: u16, w: u16, h: u16) -> Self {
        Self::uv_rect(tex, UvRect::from_xywh(u, v, w, h))
    }

    /// Creates a sprite cropped to a typed [`UvRect`].
    #[inline]
    pub const fn uv_rect(tex: TextureHandle, uv: UvRect) -> Self {
        Self::region(tex, uv.to_bounds())
    }

    #[inline]
    pub const fn uv(mut self, uv: UvRect) -> Self {
        self.params.uv_rect = Some(uv.to_bounds());
        self
    }

    #[inline]
    pub const fn at(mut self, x: f32, y: f32) -> Self {
        self.params.x = x;
        self.params.y = y;
        self
    }

    #[inline]
    pub const fn size(mut self, w: f32, h: f32) -> Self {
        self.params.width = Some(w);
        self.params.height = Some(h);
        self
    }

    #[inline]
    pub const fn scale(mut self, uniform: f32) -> Self {
        self.params.scale_x = uniform;
        self.params.scale_y = uniform;
        self
    }

    #[inline]
    pub const fn scale_xy(mut self, sx: f32, sy: f32) -> Self {
        self.params.scale_x = sx;
        self.params.scale_y = sy;
        self
    }

    /// Rotates the sprite around its center by `angle_rad` radians.
    #[inline]
    pub const fn rotate(mut self, angle_rad: f32) -> Self {
        self.angle_rad = angle_rad;
        self
    }

    /// Sets standard sRGB `0..=255` sprite tint (`WHITE` = 1.0x neutral brightness).
    #[inline]
    pub const fn tint(mut self, color: Rgba32) -> Self {
        self.params = self.params.tint(color);
        self
    }

    /// Opts into raw GS `Modulate` color (`128` = 1.0x, `255` = 2.0x overbright).
    #[inline]
    pub const fn overbright_tint(mut self, raw_gs_rgba: Rgba32) -> Self {
        self.params = self.params.overbright_tint(raw_gs_rgba);
        self
    }

    #[inline]
    pub const fn flip_x(mut self, flip: bool) -> Self {
        self.params.flip_x = flip;
        self
    }

    #[inline]
    pub const fn flip_y(mut self, flip: bool) -> Self {
        self.params.flip_y = flip;
        self
    }

    /// Selects GS texture filtering (`TexFilter::Nearest` for crisp pixel art or `TexFilter::Linear`).
    #[inline]
    pub const fn filter(mut self, filter: TexFilter) -> Self {
        self.params.filter = filter;
        self
    }

    /// Selects GS alpha blending mode (`Alpha`, `Additive`, `Opaque`, etc.).
    #[inline]
    pub const fn blend(mut self, blend: BlendMode) -> Self {
        self.params.blend = blend;
        self
    }

    /// Selects GS texture function (`Modulate`, `Decal`, `Highlight`, `Highlight2`).
    #[inline]
    pub const fn tex_function(mut self, tfx: TexFunction) -> Self {
        self.params.tex_function = tfx;
        self
    }

    /// Draws this sprite immediately (delegates to rotated quad path automatically when rotated).
    #[inline]
    pub fn draw(self) {
        if self.angle_rad != 0.0 {
            rt::with_app(|app| app.draw_sprite_rotated_params(self.tex, self.params, self.angle_rad));
        } else {
            api::draw_sprite_ex(self.tex, self.params);
        }
    }

    /// Draws this sprite inside an open [`DrawBatch`] without re-locking the runtime.
    #[inline]
    pub fn draw_in(self, batch: &mut DrawBatch<'_>) {
        if self.angle_rad != 0.0 {
            batch
                .app
                .draw_sprite_rotated_params(self.tex, self.params, self.angle_rad);
        } else {
            batch.app.draw_sprite_ex(self.tex, self.params);
        }
    }
}

/// Single-lock batched 2D drawing context passed to [`Draw::batch`], eliminating per-primitive
/// `DI`/`EI` runtime lock churn across HUD panels, starfields, sprites, text, and particle bursts.
pub struct DrawBatch<'a> {
    app: &'a mut Ps2App,
}

impl DrawBatch<'_> {
    #[inline]
    pub fn scissor(&mut self, x0: u16, y0: u16, x1: u16, y1: u16) -> &mut Self {
        self.app.set_scissor(x0, y0, x1, y1);
        self
    }

    #[inline]
    pub fn reset_scissor(&mut self) -> &mut Self {
        self.app.reset_scissor();
        self
    }

    #[inline]
    pub fn pixel(&mut self, x: f32, y: f32, color: Rgba32) -> &mut Self {
        self.app.draw_pixel(x, y, color, BlendMode::Alpha);
        self
    }

    #[inline]
    pub fn pixel_blend(&mut self, x: f32, y: f32, color: Rgba32, blend: BlendMode) -> &mut Self {
        self.app.draw_pixel(x, y, color, blend);
        self
    }

    #[inline]
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: Rgba32) -> &mut Self {
        self.app.draw_line_2d(x0, y0, x1, y1, color);
        self
    }

    #[inline]
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba32) -> &mut Self {
        self.app.draw_rect_2d(x, y, w, h, color);
        self
    }

    #[inline]
    pub fn rect_of(&mut self, r: Rect, color: Rgba32) -> &mut Self {
        self.app.draw_rect_2d(r.x, r.y, r.w, r.h, color);
        self
    }

    #[inline]
    pub fn rect_outline(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        thickness: f32,
        color: Rgba32,
    ) -> &mut Self {
        self.app
            .draw_rect_outline_2d(Rect::new(x, y, w, h), thickness, color);
        self
    }

    #[inline]
    pub fn rect_gradient(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        top: Rgba32,
        bottom: Rgba32,
    ) -> &mut Self {
        self.app
            .draw_gradient_rect_2d(Rect::new(x, y, w, h), top, bottom);
        self
    }

    #[inline]
    pub fn panel(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        bg: Rgba32,
        border: Rgba32,
    ) -> &mut Self {
        self.app.draw_panel_2d(x, y, w, h, bg, border);
        self
    }

    #[inline]
    pub fn panel_of(&mut self, r: Rect, bg: Rgba32, border: Rgba32) -> &mut Self {
        self.app.draw_panel_2d(r.x, r.y, r.w, r.h, bg, border);
        self
    }

    #[inline]
    pub fn progress_bar(&mut self, r: Rect, ratio: f32, bg: Rgba32, fill: Rgba32) -> &mut Self {
        self.app.draw_progress_bar_2d(r, ratio, bg, fill);
        self
    }

    #[inline]
    pub fn triangle(
        &mut self,
        p0: [f32; 2],
        p1: [f32; 2],
        p2: [f32; 2],
        colors: [Rgba32; 3],
        blend: BlendMode,
    ) -> &mut Self {
        self.app.draw_triangle(p0, p1, p2, colors, blend);
        self
    }

    #[inline]
    pub fn quad(&mut self, corners: [[f32; 2]; 4], colors: [Rgba32; 4], blend: BlendMode) -> &mut Self {
        self.app.draw_quad(corners, colors, blend);
        self
    }

    #[inline]
    pub fn circle(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        color: Rgba32,
        filled: bool,
    ) -> &mut Self {
        self.app
            .draw_circle(cx, cy, radius, 24, color, filled, BlendMode::Alpha);
        self
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn circle_ex(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        segments: usize,
        color: Rgba32,
        filled: bool,
        blend: BlendMode,
    ) -> &mut Self {
        self.app
            .draw_circle(cx, cy, radius, segments, color, filled, blend);
        self
    }

    #[inline]
    pub fn sprite(&mut self, tex: TextureHandle, x: f32, y: f32) -> &mut Self {
        self.app.draw_sprite(tex, x, y);
        self
    }

    #[inline]
    pub fn sprite_ex(&mut self, tex: TextureHandle, params: SpriteParams) -> &mut Self {
        self.app.draw_sprite_ex(tex, params);
        self
    }

    /// Draws a sprite cropped to `[u0, v0, u1, v1]` texel bounds inside this batch.
    #[inline]
    pub fn sprite_region(
        &mut self,
        tex: TextureHandle,
        uv_bounds: [u16; 4],
        x: f32,
        y: f32,
    ) -> &mut Self {
        let [u0, v0, u1, v1] = uv_bounds;
        self.app
            .draw_sprite_ex(tex, SpriteParams::at(x, y).uv(u0, v0, u1, v1));
        self
    }

    /// Draws an atlas sub-region (`[u, v, region_w, region_h]`) inside this batch.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn atlas(
        &mut self,
        tex: TextureHandle,
        region_xywh: [u16; 4],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: Rgba32,
    ) -> &mut Self {
        let [u, v, rw, rh] = region_xywh;
        self.atlas_uv(tex, UvRect::from_xywh(u, v, rw, rh), x, y, w, h, tint)
    }

    /// Draws an atlas sub-region specified by [`UvRect`] inside this batch.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn atlas_uv(
        &mut self,
        tex: TextureHandle,
        uv: UvRect,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: Rgba32,
    ) -> &mut Self {
        self.app.draw_sprite_ex(
            tex,
            SpriteParams::at(x, y)
                .size(w, h)
                .uv(uv.u0, uv.v0, uv.u1, uv.v1)
                .tint(tint),
        );
        self
    }

    /// Draws a rotated textured quad inside this batch without re-locking the runtime.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn sprite_rotated(
        &mut self,
        tex: TextureHandle,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        angle_rad: f32,
        tint: Rgba32,
        filter: TexFilter,
        blend: BlendMode,
    ) -> &mut Self {
        self.app
            .draw_sprite_transformed(tex, x, y, w, h, angle_rad, tint, filter, blend);
        self
    }

    /// Draws a 9-slice scalable UI panel inside this batch.
    #[inline]
    pub fn nine_slice(
        &mut self,
        tex: TextureHandle,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        border: f32,
    ) -> &mut Self {
        self.app.draw_nine_slice(tex, x, y, w, h, border);
        self
    }

    /// Draws a culled 2D tilemap inside this batch and returns the visible tile count.
    #[inline]
    pub fn tilemap(
        &mut self,
        tex: TextureHandle,
        tilemap: &TileMap<'_>,
        cam_x: f32,
        cam_y: f32,
        tint: Rgba32,
    ) -> usize {
        self.app.draw_tilemap(tex, tilemap, cam_x, cam_y, tint)
    }

    /// Draws built-in 5x7 text inside this batch without re-locking the runtime.
    #[inline]
    pub fn text(&mut self, x: f32, y: f32, color: Rgba32, msg: &str) -> &mut Self {
        self.app.text(x, y, color, msg);
        self
    }

    /// Draws scaled built-in 5x7 text inside this batch.
    #[inline]
    pub fn text_scaled(&mut self, x: f32, y: f32, scale: f32, color: Rgba32, msg: &str) -> &mut Self {
        self.app.draw_font_text_styled(
            FontHandle::DEFAULT,
            x,
            y,
            TextStyle::new(color).scale(scale),
            msg,
        );
        self
    }

    /// Draws centered built-in 5x7 text inside this batch.
    #[inline]
    pub fn text_center(&mut self, x: f32, y: f32, color: Rgba32, msg: &str) -> &mut Self {
        self.app.draw_font_text_styled(
            FontHandle::DEFAULT,
            x,
            y,
            TextStyle::new(color).align(TextAlign::Center),
            msg,
        );
        self
    }

    /// Draws right-aligned built-in 5x7 text inside this batch.
    #[inline]
    pub fn text_right(&mut self, x: f32, y: f32, color: Rgba32, msg: &str) -> &mut Self {
        self.app.draw_font_text_styled(
            FontHandle::DEFAULT,
            x,
            y,
            TextStyle::new(color).align(TextAlign::Right),
            msg,
        );
        self
    }

    /// Draws text with any [`FontHandle`] and [`TextStyle`] inside this batch.
    #[inline]
    pub fn text_styled(
        &mut self,
        font: FontHandle,
        x: f32,
        y: f32,
        style: TextStyle,
        msg: &str,
    ) -> &mut Self {
        self.app.draw_font_text_styled(font, x, y, style, msg);
        self
    }

    /// Draws formatted built-in text (`format_args!(...)`) inside this batch with zero heap allocation.
    #[inline]
    pub fn text_fmt(&mut self, x: f32, y: f32, color: Rgba32, args: Arguments<'_>) -> &mut Self {
        self.app.text_fmt(x, y, color, args);
        self
    }

    /// Draws formatted styled text (`format_args!(...)`) inside this batch with zero heap allocation.
    #[inline]
    pub fn text_styled_fmt(
        &mut self,
        font: FontHandle,
        x: f32,
        y: f32,
        style: TextStyle,
        args: Arguments<'_>,
    ) -> &mut Self {
        let formatted = format_stack::<192>(args);
        self.app
            .draw_font_text_styled(font, x, y, style, formatted.as_str());
        self
    }

    /// Draws a vertical scrollbar inside this batch without re-locking the runtime.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn scrollbar(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        scroll: usize,
        visible: usize,
        total: usize,
        track_col: Rgba32,
        thumb_col: Rgba32,
    ) -> &mut Self {
        crate::ui::draw_scrollbar_on(
            self.app, x, y, w, h, scroll, visible, total, track_col, thumb_col,
        );
        self
    }
}

/// Immediate 2D GS drawing API (`Draw::batch`, `pixel`, `line`, `rect`, `triangle`, `quad`, `circle`, `sprite`, `tilemap`).
pub struct Draw;

impl Draw {
    /// Opens a single-lock 2D drawing batch so many primitives share one runtime borrow.
    #[inline]
    pub fn batch<R>(f: impl FnOnce(&mut DrawBatch<'_>) -> R) -> R {
        rt::with_app(|app| {
            let mut batch = DrawBatch { app };
            f(&mut batch)
        })
    }
    #[inline]
    pub fn pixel(x: f32, y: f32, color: Rgba32) {
        rt::with_app(|app| app.draw_pixel(x, y, color, BlendMode::Alpha));
    }

    #[inline]
    pub fn line(x0: f32, y0: f32, x1: f32, y1: f32, color: Rgba32) {
        api::draw_line(x0, y0, x1, y1, color);
    }

    #[inline]
    pub fn rect(x: f32, y: f32, w: f32, h: f32, color: Rgba32) {
        api::draw_rect(x, y, w, h, color);
    }

    #[inline]
    pub fn rect_outline(x: f32, y: f32, w: f32, h: f32, thickness: f32, color: Rgba32) {
        api::draw_rect_outline(x, y, w, h, thickness, color);
    }

    #[inline]
    pub fn rect_gradient(x: f32, y: f32, w: f32, h: f32, top: Rgba32, bottom: Rgba32) {
        api::draw_gradient_rect(x, y, w, h, top, bottom);
    }

    #[inline]
    pub fn triangle(p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], colors: [Rgba32; 3], blend: BlendMode) {
        rt::with_app(|app| app.draw_triangle(p0, p1, p2, colors, blend));
    }

    #[inline]
    pub fn quad(corners: [[f32; 2]; 4], colors: [Rgba32; 4], blend: BlendMode) {
        rt::with_app(|app| app.draw_quad(corners, colors, blend));
    }

    #[inline]
    pub fn circle(cx: f32, cy: f32, radius: f32, color: Rgba32, filled: bool) {
        rt::with_app(|app| app.draw_circle(cx, cy, radius, 24, color, filled, BlendMode::Alpha));
    }

    #[inline]
    pub fn sprite(tex: TextureHandle, x: f32, y: f32) {
        rt::with_app(|app| app.draw_sprite(tex, x, y));
    }

    /// Allocates a mutable `PSMCT32` RGBA canvas texture in GS VRAM (e.g. for raytracers / software buffers).
    #[inline]
    pub fn create_rgba_texture(name: &str, width: u16, height: u16) -> Option<TextureHandle> {
        crate::api_media::try_create_rgba_texture(name, width, height).ok()
    }

    /// Streams 16-byte aligned `PSMCT32` pixels (`width * height * 4` bytes, GS alpha `0x80` = opaque) to VRAM.
    #[inline]
    pub fn update_rgba_texture(tex: TextureHandle, rgba_pixels: &[u8]) -> bool {
        crate::api_media::try_update_rgba_texture(tex, rgba_pixels).is_ok()
    }

    /// Decodes a runtime BMP, TGA, PNG, JPEG, or ICO byte slice into `scratch_rgba` and atomically
    /// uploads it as a GS VRAM texture (rolls back VRAM allocation if upload validation fails).
    pub fn load_image_bytes(
        name: &str,
        raw_bytes: &[u8],
        scratch_rgba: &mut [u8],
    ) -> Option<TextureHandle> {
        let meta = ps2_engine::image_decode::decode_image_auto(raw_bytes, scratch_rgba).ok()?;
        let pixels = scratch_rgba.get(..meta.byte_len)?;
        crate::api_media::try_create_and_upload_rgba_texture(name, meta.width, meta.height, pixels)
            .ok()
    }

    #[inline]
    pub fn panel(x: f32, y: f32, w: f32, h: f32, bg: Rgba32, border: Rgba32) {
        api::draw_panel(x, y, w, h, bg, border);
    }

    /// Draws an atlas sub-region (`[u, v, region_w, region_h]`) at `(x, y)` sized to `(w, h)`.
    #[inline]
    pub fn atlas(
        tex: TextureHandle,
        region_xywh: [u16; 4],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: Rgba32,
    ) {
        let [u, v, rw, rh] = region_xywh;
        Self::atlas_uv(tex, UvRect::from_xywh(u, v, rw, rh), x, y, w, h, tint);
    }

    /// Draws a typed [`UvRect`] atlas sub-region at `(x, y)` sized to `(w, h)`.
    #[inline]
    pub fn atlas_uv(
        tex: TextureHandle,
        uv: UvRect,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: Rgba32,
    ) {
        api::draw_sprite_ex(
            tex,
            SpriteParams::at(x, y)
                .size(w, h)
                .uv(uv.u0, uv.v0, uv.u1, uv.v1)
                .tint(tint),
        );
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn sprite_rotated(
        tex: TextureHandle,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        angle_rad: f32,
        tint: Rgba32,
        filter: TexFilter,
        blend: BlendMode,
    ) {
        rt::with_app(|app| app.draw_sprite_transformed(tex, x, y, w, h, angle_rad, tint, filter, blend));
    }

    #[inline]
    pub fn tilemap(
        tex: TextureHandle,
        tilemap: &TileMap<'_>,
        cam_x: f32,
        cam_y: f32,
        tint: Rgba32,
    ) -> usize {
        rt::with_app(|app| app.draw_tilemap(tex, tilemap, cam_x, cam_y, tint))
    }
}
