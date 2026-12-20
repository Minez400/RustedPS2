//! 2D Sprite & 9-slice UI panel renderer using exact GS `UV` fixed-point texel coordinates.

use ps2_formats::Rgba32;
use ps2_gs::tex_regs::{
    encode_alpha, encode_clamp, encode_tex1, AlphaConfig, BlendMode, ClampMode, TexFilter,
    TexFunction,
};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{coord_to_gs_fixed4, encode_xyz2, GsPrimConfig, GsPrimType, GsReg, GsTestConfig};

use crate::material::patch_tex0_tfx;
use crate::texture::TextureInfo;
use crate::ui::{encode_uv, encode_uv_fixed4, UiContext};

/// Builder-style configuration for [`crate::app::Ps2App::draw_sprite_ex`].
///
/// Colors passed to [`SpriteParams::tint`] use standard sRGB `0..=255` RGB (auto-converted to GS
/// `0..=128` modulation so `Rgba32::WHITE` renders at exact `1.0x` brightness). Use
/// [`SpriteParams::overbright_tint`] to opt into raw GS `0..=255` overbright modulation (`2.0x`).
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
    pub overbright: bool,
    pub flip_x: bool,
    pub flip_y: bool,
    pub filter: TexFilter,
    pub blend: BlendMode,
    pub tex_function: TexFunction,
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
            overbright: false,
            flip_x: false,
            flip_y: false,
            filter: TexFilter::Nearest,
            blend: BlendMode::Alpha,
            tex_function: TexFunction::Modulate,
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
    pub const fn scale_xy(mut self, sx: f32, sy: f32) -> Self {
        self.scale_x = sx;
        self.scale_y = sy;
        self
    }

    #[inline]
    pub const fn uv(mut self, u0: u16, v0: u16, u1: u16, v1: u16) -> Self {
        self.uv_rect = Some([u0, v0, u1, v1]);
        self
    }

    /// Sets standard sRGB `0..=255` sprite tint (`WHITE` = 1.0x neutral brightness).
    #[inline]
    pub const fn tint(mut self, color: Rgba32) -> Self {
        self.tint = color;
        self.overbright = false;
        self
    }

    /// Opts into raw GS `Modulate` color (`128` = 1.0x, `255` = 2.0x overbright).
    #[inline]
    pub const fn overbright_tint(mut self, raw_gs_rgba: Rgba32) -> Self {
        self.tint = raw_gs_rgba;
        self.overbright = true;
        self
    }

    /// Returns the GS `RGBAQ` color actually written to hardware (`to_tint()` unless `overbright`).
    #[inline]
    pub const fn effective_gs_tint(self) -> Rgba32 {
        if self.overbright {
            self.tint
        } else {
            self.tint.to_tint()
        }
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

    #[inline]
    pub const fn filter(mut self, filter: TexFilter) -> Self {
        self.filter = filter;
        self
    }

    #[inline]
    pub const fn blend(mut self, blend: BlendMode) -> Self {
        self.blend = blend;
        self
    }

    #[inline]
    pub const fn tex_function(mut self, tfx: TexFunction) -> Self {
        self.tex_function = tfx;
        self
    }
}

/// Tracks active GS sprite state to skip redundant register writes across consecutive same-atlas quads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GsSpriteBatchCache {
    active_state: Option<(u64, TexFilter, BlendMode)>,
}

impl GsSpriteBatchCache {
    #[inline]
    pub const fn new() -> Self {
        Self { active_state: None }
    }

    #[inline]
    pub const fn is_active(&self) -> bool {
        self.active_state.is_some()
    }

    #[inline]
    pub fn reset(&mut self) {
        self.active_state = None;
    }
}

#[inline]
fn sprite_uv_pair(u0: u16, v0: u16, u1: u16, v1: u16, filter: TexFilter) -> (u64, u64) {
    if filter == TexFilter::Linear {
        let inset = |a: u16, b: u16| -> (u16, u16) {
            let fa = a.saturating_mul(16).min(0x3FFF);
            let fb = b.saturating_mul(16).min(0x3FFF);
            if fb >= fa + 32 {
                (fa + 8, fb - 8)
            } else if fa >= fb + 32 {
                (fa - 8, fb + 8)
            } else {
                (fa, fb)
            }
        };
        let (iu0, iu1) = inset(u0, u1);
        let (iv0, iv1) = inset(v0, v1);
        (encode_uv_fixed4(iu0, iv0), encode_uv_fixed4(iu1, iv1))
    } else {
        (encode_uv(u0, v0), encode_uv(u1, v1))
    }
}

/// Emits one textured GS `Sprite` quad using [`GsSpriteBatchCache`] to omit redundant `TEX0`/`ALPHA`/`CLAMP`/`PRIM`
/// writes when consecutive sprites share the same texture, filter, and blend mode.
pub fn emit_sprite_quad_cached<const N: usize>(
    pkt: &mut GifPacket<N>,
    ui: &UiContext,
    tex: &TextureInfo,
    params: SpriteParams,
    cache: &mut GsSpriteBatchCache,
    mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
) {
    if pkt.remaining() < 16 {
        let was_len = pkt.len();
        flush_if_needed(pkt);
        if pkt.len() < was_len {
            cache.reset();
        }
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

    let eff_tex0 = patch_tex0_tfx(tex.tex0, params.tex_function);
    let state_key = (eff_tex0, params.filter, params.blend);
    if cache.active_state != Some(state_key) {
        let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(params.blend.alpha_config()));
        let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::alpha_greater(0x01).encode());
        let _ = pkt.push_ad(GsReg::Tex0_1, eff_tex0);
        let _ = pkt.push_ad(GsReg::Tex1_1, encode_tex1(params.filter));
        let _ = pkt.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Clamp, ClampMode::Clamp));

        let prim = GsPrimConfig {
            textured: true,
            use_uv: true,
            alpha_blend: params.blend.uses_alpha_blend() || params.tint.a < 0x80,
            ..GsPrimConfig::flat(GsPrimType::Sprite)
        };
        let _ = pkt.push_ad(GsReg::Prim, prim.encode());
        cache.active_state = Some(state_key);
    }

    let (uv_start, uv_end) = sprite_uv_pair(u0, v0, u1, v1, params.filter);
    let _ = pkt.push_ad(GsReg::Rgbaq, params.effective_gs_tint().to_gs_rgbaq(1.0));
    let _ = pkt.push_ad(GsReg::Uv, uv_start);
    let _ = pkt.push_ad(
        GsReg::Xyz2,
        encode_xyz2(
            coord_to_gs_fixed4(params.x, ui.origin_x),
            coord_to_gs_fixed4(params.y, ui.origin_y),
            0,
        ),
    );
    let _ = pkt.push_ad(GsReg::Uv, uv_end);
    let _ = pkt.push_ad(
        GsReg::Xyz2,
        encode_xyz2(
            coord_to_gs_fixed4(params.x + draw_w, ui.origin_x),
            coord_to_gs_fixed4(params.y + draw_h, ui.origin_y),
            0,
        ),
    );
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
    if pkt.remaining() < 18 {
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

    let eff_tex0 = patch_tex0_tfx(tex.tex0, params.tex_function);
    let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(params.blend.alpha_config()));
    let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::alpha_greater(0x01).encode());
    let _ = pkt.push_ad(GsReg::Tex0_1, eff_tex0);
    let _ = pkt.push_ad(GsReg::Tex1_1, encode_tex1(params.filter));
    let _ = pkt.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Clamp, ClampMode::Clamp));

    let prim = GsPrimConfig {
        textured: true,
        use_uv: true,
        alpha_blend: params.blend.uses_alpha_blend() || params.tint.a < 0x80,
        ..GsPrimConfig::flat(GsPrimType::Sprite)
    };
    let _ = pkt.push_ad(GsReg::Prim, prim.encode());
    let (uv_start, uv_end) = sprite_uv_pair(u0, v0, u1, v1, params.filter);
    let _ = pkt.push_ad(GsReg::Rgbaq, params.effective_gs_tint().to_gs_rgbaq(1.0));
    let _ = pkt.push_ad(GsReg::Uv, uv_start);
    let _ = pkt.push_ad(
        GsReg::Xyz2,
        encode_xyz2(
            coord_to_gs_fixed4(params.x, ui.origin_x),
            coord_to_gs_fixed4(params.y, ui.origin_y),
            0,
        ),
    );
    let _ = pkt.push_ad(GsReg::Uv, uv_end);
    let _ = pkt.push_ad(
        GsReg::Xyz2,
        encode_xyz2(
            coord_to_gs_fixed4(params.x + draw_w, ui.origin_x),
            coord_to_gs_fixed4(params.y + draw_h, ui.origin_y),
            0,
        ),
    );
    if params.blend != BlendMode::Alpha {
        let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
    }
    if params.filter != TexFilter::Nearest {
        let _ = pkt.push_ad(GsReg::Tex1_1, encode_tex1(TexFilter::Nearest));
    }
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
    if ns.w <= 0.1 || ns.h <= 0.1 {
        return;
    }
    let tw = tex.content_w.max(2);
    let th = tex.content_h.max(2);
    let bx_px = (ns.border.max(1.0) as u16).min(tw / 2);
    let by_px = (ns.border.max(1.0) as u16).min(th / 2);
    let bx = ns.border.max(0.0).min(ns.w * 0.45);
    let by = ns.border.max(0.0).min(ns.h * 0.45);

    let xs = [ns.x, ns.x + bx, ns.x + ns.w - bx, ns.x + ns.w];
    let ys = [ns.y, ns.y + by, ns.y + ns.h - by, ns.y + ns.h];
    let us = [0u16, bx_px, tw - bx_px, tw];
    let vs = [0u16, by_px, th - by_px, th];
    let mut cache = GsSpriteBatchCache::new();

    for row in 0..3 {
        for col in 0..3 {
            let cw = xs[col + 1] - xs[col];
            let ch = ys[row + 1] - ys[row];
            if cw <= 0.1 || ch <= 0.1 {
                continue;
            }
            emit_sprite_quad_cached(
                pkt,
                ui,
                tex,
                SpriteParams::at(xs[col], ys[row])
                    .size(cw, ch)
                    .uv(us[col], vs[row], us[col + 1], vs[row + 1])
                    .tint(ns.tint),
                &mut cache,
                &mut flush_if_needed,
            );
        }
    }
    if pkt.remaining() < 2 {
        flush_if_needed(pkt);
    }
    let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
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
