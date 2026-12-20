//! Phase 2 modular 2D rendering helpers implemented on [`crate::app::Ps2App`].

use ps2_formats::Rgba32;
use ps2_gs::tex_regs::{BlendMode, TexFilter};

use crate::app::Ps2App;
use crate::draw2d::{Draw2d, TransformedSprite};
use crate::texture::{TextureHandle, TextureInfo};
use crate::tilemap::TileMap;
use crate::ui::UiContext;

impl Ps2App {
    fn ensure_2d_overlay(&mut self, need_qwords: usize) {
        self.ensure_overlay();
        if self.pkt.remaining() < need_qwords {
            Self::flush_gif_if_needed(&mut self.pkt);
        }
    }

    pub fn set_scissor(&mut self, x0: u16, y0: u16, x1: u16, y1: u16) {
        self.ensure_2d_overlay(2);
        Draw2d::emit_scissor(&mut self.pkt, &self.ui, x0, y0, x1, y1);
    }

    pub fn reset_scissor(&mut self) {
        let (w, h) = self.active_viewport();
        self.ensure_2d_overlay(2);
        Draw2d::emit_reset_scissor(&mut self.pkt, &self.ui, w, h);
    }

    pub fn draw_pixel(&mut self, x: f32, y: f32, color: Rgba32, blend: BlendMode) {
        self.ensure_2d_overlay(6);
        Draw2d::emit_pixel(&mut self.pkt, &self.ui, x, y, color, blend);
    }

    pub fn draw_triangle(
        &mut self,
        p0: [f32; 2],
        p1: [f32; 2],
        p2: [f32; 2],
        colors: [Rgba32; 3],
        blend: BlendMode,
    ) {
        self.ensure_2d_overlay(12);
        Draw2d::emit_triangle(&mut self.pkt, &self.ui, p0, p1, p2, colors, blend);
    }

    pub fn draw_quad(
        &mut self,
        corners: [[f32; 2]; 4],
        colors: [Rgba32; 4],
        blend: BlendMode,
    ) {
        self.ensure_2d_overlay(14);
        Draw2d::emit_quad(&mut self.pkt, &self.ui, corners, colors, blend);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_circle(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        segments: usize,
        color: Rgba32,
        filled: bool,
        blend: BlendMode,
    ) {
        self.ensure_2d_overlay(64);
        Draw2d::emit_circle(&mut self.pkt, &self.ui, cx, cy, radius, segments, color, filled, blend);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_sprite_transformed(
        &mut self,
        tex_handle: TextureHandle,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        angle_rad: f32,
        tint: Rgba32,
        filter: TexFilter,
        blend: BlendMode,
    ) {
        let info: TextureInfo = self.textures.resolve_or_fallback(tex_handle);
        self.ensure_2d_overlay(22);
        let ui: &UiContext = &self.ui;
        Draw2d::emit_transformed_sprite(
            &mut self.pkt,
            ui,
            &info,
            TransformedSprite {
                x,
                y,
                w,
                h,
                pivot_x: w * 0.5,
                pivot_y: h * 0.5,
                angle_rad,
                uv_rect: [0, 0, info.content_w, info.content_h],
                tint,
                filter,
                blend,
                flip_x: false,
                flip_y: false,
            },
            Self::flush_gif_if_needed,
        );
    }

    /// Draws a rotated/transformed sprite with full [`crate::sprite::SpriteParams`] fidelity
    /// (`uv_rect`, `scale_x/y`, `width/height`, `flip_x/y`, `filter`, `blend`, `tint`).
    pub fn draw_sprite_rotated_params(
        &mut self,
        tex_handle: TextureHandle,
        params: crate::sprite::SpriteParams,
        angle_rad: f32,
    ) {
        let info: TextureInfo = self.textures.resolve_or_fallback(tex_handle);
        let uv_rect = params
            .uv_rect
            .unwrap_or([0, 0, info.content_w, info.content_h]);
        let src_w = f32::from(uv_rect[2].saturating_sub(uv_rect[0]).max(1));
        let src_h = f32::from(uv_rect[3].saturating_sub(uv_rect[1]).max(1));
        let w = params.width.unwrap_or(src_w) * params.scale_x;
        let h = params.height.unwrap_or(src_h) * params.scale_y;
        self.ensure_2d_overlay(22);
        let ui: &UiContext = &self.ui;
        Draw2d::emit_transformed_sprite(
            &mut self.pkt,
            ui,
            &info,
            TransformedSprite {
                x: params.x,
                y: params.y,
                w,
                h,
                pivot_x: w * 0.5,
                pivot_y: h * 0.5,
                angle_rad,
                uv_rect,
                tint: params.tint,
                filter: params.filter,
                blend: params.blend,
                flip_x: params.flip_x,
                flip_y: params.flip_y,
            },
            Self::flush_gif_if_needed,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_tilemap(
        &mut self,
        tex_handle: TextureHandle,
        tilemap: &TileMap<'_>,
        cam_x: f32,
        cam_y: f32,
        tint: Rgba32,
    ) -> usize {
        let info = self.textures.resolve_or_fallback(tex_handle);
        let (w, h) = self.active_viewport();
        self.ensure_2d_overlay(20);
        let ui: &UiContext = &self.ui;
        tilemap.emit_visible(
            &mut self.pkt,
            ui,
            &info,
            cam_x,
            cam_y,
            f32::from(w),
            f32::from(h),
            tint,
            Self::flush_gif_if_needed,
        )
    }
}
