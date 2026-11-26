//! 2D Sprite & 9-slice UI panel renderer using exact GS `UV` fixed-point texel coordinates.

use ps2_formats::Rgba32;
use ps2_gs::tex_regs::{encode_alpha, encode_clamp, AlphaConfig, ClampMode};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{coord_to_gs_fixed4, encode_xyz2, GsPrimConfig, GsPrimType, GsReg, GsTestConfig};

use crate::texture::TextureInfo;
use crate::ui::{encode_uv, UiContext};

/// Builder-style configuration for [`crate::app::Ps2App::draw_sprite_ex`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteParams {
    pub x: f32,
    pub y: f32,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub scale_x: f32,
    pub scale_y: f32,
    pub uv_rect: Option<[u16; 4]>,
    pub tint: Rgba32,
    pub flip_x: bool,
    pub flip_y: bool,
}

impl SpriteParams {
    #[inline]
    pub const fn at(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            width: None,
            height: None,
            scale_x: 1.0,
            scale_y: 1.0,
            uv_rect: None,
            tint: Rgba32::WHITE,
            flip_x: false,
            flip_y: false,
        }
    }

    #[inline]
    pub const fn size(mut self, w: f32, h: f32) -> Self {
        self.width = Some(w);
        self.height = Some(h);
        self
    }

    #[inline]
    pub const fn scale(mut self, uniform: f32) -> Self {
        self.scale_x = uniform;
        self.scale_y = uniform;
        self
    }

    #[inline]
    pub const fn uv(mut self, u0: u16, v0: u16, u1: u16, v1: u16) -> Self {
        self.uv_rect = Some([u0, v0, u1, v1]);
        self
    }

    #[inline]
    pub const fn tint(mut self, color: Rgba32) -> Self {
        self.tint = color;
        self
    }

    #[inline]
    pub const fn flip_x(mut self, flip: bool) -> Self {
        self.flip_x = flip;
        self
    }

    #[inline]
    pub const fn flip_y(mut self, flip: bool) -> Self {
        self.flip_y = flip;
        self
    }
}

/// Emits one textured GS `Sprite` quad respecting NPOT `content_w/content_h` and alpha cutout + blending,
/// flushing the GIF packet if remaining space drops below 16 QWs.
pub fn emit_sprite_quad_flushed<const N: usize>(
    pkt: &mut GifPacket<N>,
    ui: &UiContext,
    tex: &TextureInfo,
    params: SpriteParams,
    mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
) {
    if pkt.remaining() < 16 {
        flush_if_needed(pkt);
    }
    let [mut u0, mut v0, mut u1, mut v1] = params
        .uv_rect
        .unwrap_or([0, 0, tex.content_w, tex.content_h]);
    let base_w = (u1.abs_diff(u0) as f32).max(1.0);
    let base_h = (v1.abs_diff(v0) as f32).max(1.0);
    let draw_w = params.width.unwrap_or(base_w * params.scale_x);
    let draw_h = params.height.unwrap_or(base_h * params.scale_y);

    if params.flip_x {
        core::mem::swap(&mut u0, &mut u1);
    }
    if params.flip_y {
        core::mem::swap(&mut v0, &mut v1);
    }

    let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
    let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::alpha_greater(0x01).encode());
    let _ = pkt.push_ad(GsReg::Tex0_1, tex.tex0);
    let _ = pkt.push_ad(GsReg::Tex1_1, 0x01);
    let _ = pkt.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Clamp, ClampMode::Clamp));

    let prim = GsPrimConfig {
        textured: true,
        use_uv: true,
        alpha_blend: true,
        ..GsPrimConfig::flat(GsPrimType::Sprite)
    };
    let _ = pkt.push_ad(GsReg::Prim, prim.encode());
    let _ = pkt.push_ad(GsReg::Rgbaq, params.tint.to_gs_rgbaq(1.0));
    let _ = pkt.push_ad(GsReg::Uv, encode_uv(u0, v0));
    let _ = pkt.push_ad(
        GsReg::Xyz2,
        encode_xyz2(
            coord_to_gs_fixed4(params.x, ui.origin_x),
            coord_to_gs_fixed4(params.y, ui.origin_y),
            0,
        ),
    );
    let _ = pkt.push_ad(GsReg::Uv, encode_uv(u1, v1));
    let _ = pkt.push_ad(
        GsReg::Xyz2,
        encode_xyz2(
            coord_to_gs_fixed4(params.x + draw_w, ui.origin_x),
            coord_to_gs_fixed4(params.y + draw_h, ui.origin_y),
            0,
        ),
    );
    let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
}

/// Emits one textured GS `Sprite` quad respecting NPOT `content_w/content_h` and alpha cutout + blending.
pub fn emit_sprite_quad<const N: usize>(
    pkt: &mut GifPacket<N>,
    ui: &UiContext,
    tex: &TextureInfo,
    params: SpriteParams,
) {
    emit_sprite_quad_flushed(pkt, ui, tex, params, |_| {});
}

/// Parameters for [`emit_nine_slice`].
#[derive(Clone, Copy, Debug)]
pub struct NineSliceRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub border: f32,
    pub tint: Rgba32,
}

/// Draws a scalable 9-slice UI box keeping crisp corners (`border` px) regardless of target width/height,
/// flushing the GIF packet between slices if needed.
pub fn emit_nine_slice_flushed<const N: usize>(
    pkt: &mut GifPacket<N>,
    ui: &UiContext,
    tex: &TextureInfo,
    ns: NineSliceRect,
    mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
) {
    let tw = tex.content_w.max(2);
    let th = tex.content_h.max(2);
    let bx_px = (ns.border.max(1.0) as u16).min(tw / 2);
    let by_px = (ns.border.max(1.0) as u16).min(th / 2);
    let bx = ns.border.min(ns.w * 0.45);
    let by = ns.border.min(ns.h * 0.45);

    let xs = [ns.x, ns.x + bx, ns.x + ns.w - bx, ns.x + ns.w];
    let ys = [ns.y, ns.y + by, ns.y + ns.h - by, ns.y + ns.h];
    let us = [0u16, bx_px, tw - bx_px, tw];
    let vs = [0u16, by_px, th - by_px, th];

    for row in 0..3 {
        for col in 0..3 {
            let cw = xs[col + 1] - xs[col];
            let ch = ys[row + 1] - ys[row];
            if cw <= 0.1 || ch <= 0.1 {
                continue;
            }
            emit_sprite_quad_flushed(
                pkt,
                ui,
                tex,
                SpriteParams::at(xs[col], ys[row])
                    .size(cw, ch)
                    .uv(us[col], vs[row], us[col + 1], vs[row + 1])
                    .tint(ns.tint),
                &mut flush_if_needed,
            );
        }
    }
}

/// Draws a scalable 9-slice UI box keeping crisp corners (`border` px) regardless of target width/height.
pub fn emit_nine_slice<const N: usize>(
    pkt: &mut GifPacket<N>,
    ui: &UiContext,
    tex: &TextureInfo,
    ns: NineSliceRect,
) {
    emit_nine_slice_flushed(pkt, ui, tex, ns, |_| {});
}
