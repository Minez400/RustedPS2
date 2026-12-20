//! Hardware-accelerated GS 2D shape, rotated/blended sprite, scissor, and Color utilities.

use ps2_formats::Rgba32;
use ps2_gs::tex_regs::{
    encode_alpha, encode_clamp, encode_tex1, AlphaConfig, BlendMode, ClampMode, TexFilter,
};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_scissor, encode_xyz2, GsPrimConfig, GsPrimType, GsReg, GsTestConfig,
};
use ps2_vu::trig::{cos_f32, sin_f32};

use crate::texture::TextureInfo;
use crate::ui::{encode_uv_fixed4, UiContext};

/// Color helper converting CSS hex, 0..255 RGBA, and HSV into GS [`Rgba32`].
pub struct Color;

impl Color {
    /// Neutral 1.0x GS texture/font modulation color (`128, 128, 128, 0x80`).
    pub const NEUTRAL_TINT: Rgba32 = Rgba32::new(128, 128, 128, 0x80);

    /// Converts standard 0..=255 RGBA8 into PS2 GS `Rgba32` (scaling alpha `0..=255` -> `0..=0x80`).
    #[inline]
    pub const fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Rgba32 {
        let gs_a = ((a as u16 * 128 + 127) / 255) as u8;
        Rgba32::new(r, g, b, gs_a)
    }

    /// Converts standard sRGB `0..=255` RGBA into PS2 GS `Modulate` scale (`0..=0x80` on all channels).
    #[inline]
    pub const fn tint_rgba8(r: u8, g: u8, b: u8, a: u8) -> Rgba32 {
        Rgba32::new(
            ((r as u16 * 128 + 127) / 255) as u8,
            ((g as u16 * 128 + 127) / 255) as u8,
            ((b as u16 * 128 + 127) / 255) as u8,
            ((a as u16 * 128 + 127) / 255) as u8,
        )
    }

    #[inline]
    pub const fn tint_rgb(r: u8, g: u8, b: u8) -> Rgba32 {
        Self::tint_rgba8(r, g, b, 255)
    }

    #[inline]
    pub const fn tint_hex(rgb: u32) -> Rgba32 {
        Self::tint_rgba8(
            ((rgb >> 16) & 0xFF) as u8,
            ((rgb >> 8) & 0xFF) as u8,
            (rgb & 0xFF) as u8,
            255,
        )
    }

    #[inline]
    pub const fn from_hex_rgb(rgb: u32) -> Rgba32 {
        Rgba32::new(
            ((rgb >> 16) & 0xFF) as u8,
            ((rgb >> 8) & 0xFF) as u8,
            (rgb & 0xFF) as u8,
            0x80,
        )
    }

    #[inline]
    pub const fn from_hex_rgba(rgba: u32) -> Rgba32 {
        Self::from_rgba8(
            ((rgba >> 24) & 0xFF) as u8,
            ((rgba >> 16) & 0xFF) as u8,
            ((rgba >> 8) & 0xFF) as u8,
            (rgba & 0xFF) as u8,
        )
    }

    /// Converts HSV (`hue_deg` in degrees, `sat` 0..1, `val` 0..1) into opaque GS `Rgba32`.
    pub fn from_hsv(hue_deg: f32, sat: f32, val: f32) -> Rgba32 {
        let s = sat.clamp(0.0, 1.0);
        let v = val.clamp(0.0, 1.0);
        let h = ((hue_deg % 360.0) + 360.0) % 360.0;
        let c = v * s;
        let sector = h / 60.0;
        let x = c * (1.0 - libm_abs_f32((sector % 2.0) - 1.0));
        let m = v - c;
        let (r1, g1, b1) = if sector < 1.0 {
            (c, x, 0.0)
        } else if sector < 2.0 {
            (x, c, 0.0)
        } else if sector < 3.0 {
            (0.0, c, x)
        } else if sector < 4.0 {
            (0.0, x, c)
        } else if sector < 5.0 {
            (x, 0.0, c)
        } else {
            (c, 0.0, x)
        };
        Rgba32::new(
            ((r1 + m) * 255.0 + 0.5) as u8,
            ((g1 + m) * 255.0 + 0.5) as u8,
            ((b1 + m) * 255.0 + 0.5) as u8,
            0x80,
        )
    }

    #[inline]
    pub fn lerp(a: Rgba32, b: Rgba32, t: f32) -> Rgba32 {
        let w = (t.clamp(0.0, 1.0) * 256.0 + 0.5) as u16;
        let inv = 256u16.saturating_sub(w);
        let mix = |u: u8, v: u8| -> u8 { ((u as u16 * inv + v as u16 * w + 128) >> 8) as u8 };
        Rgba32::new(
            mix(a.r, b.r),
            mix(a.g, b.g),
            mix(a.b, b.b),
            mix(a.a, b.a),
        )
    }
}

#[inline]
const fn libm_abs_f32(v: f32) -> f32 {
    if v < 0.0 {
        -v
    } else {
        v
    }
}

/// Full transform, UV, filtering, and blending parameters for rotated/scaled 2D sprites.
#[derive(Clone, Copy, Debug)]
pub struct TransformedSprite {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub pivot_x: f32,
    pub pivot_y: f32,
    pub angle_rad: f32,
    pub uv_rect: [u16; 4],
    pub tint: Rgba32,
    pub filter: TexFilter,
    pub blend: BlendMode,
    pub flip_x: bool,
    pub flip_y: bool,
}

/// Stateless GS GIF packet emitters for 2D shapes, scissors, and rotated textured quads.
pub struct Draw2d;

impl Draw2d {
    pub fn emit_scissor<const N: usize>(
        pkt: &mut GifPacket<N>,
        _ui: &UiContext,
        x0: u16,
        y0: u16,
        x1: u16,
        y1: u16,
    ) {
        let _ = pkt.push_ad(
            GsReg::Scissor1,
            encode_scissor(x0, x1.max(x0), y0, y1.max(y0)),
        );
    }

    pub fn emit_reset_scissor<const N: usize>(
        pkt: &mut GifPacket<N>,
        ui: &UiContext,
        screen_w: u16,
        screen_h: u16,
    ) {
        Self::emit_scissor(
            pkt,
            ui,
            0,
            0,
            screen_w.saturating_sub(1),
            screen_h.saturating_sub(1),
        );
    }

    pub fn emit_pixel<const N: usize>(
        pkt: &mut GifPacket<N>,
        ui: &UiContext,
        x: f32,
        y: f32,
        color: Rgba32,
        blend: BlendMode,
    ) {
        let custom_alpha = blend.uses_alpha_blend();
        if custom_alpha {
            let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(blend.alpha_config()));
        }
        let prim = GsPrimConfig {
            alpha_blend: custom_alpha || color.a < 0x80,
            ..GsPrimConfig::flat(GsPrimType::Point)
        };
        let _ = pkt.push_ad(GsReg::Prim, prim.encode());
        let _ = pkt.push_ad(GsReg::Rgbaq, color.to_gs_rgbaq(1.0));
        let _ = pkt.push_ad(
            GsReg::Xyz2,
            encode_xyz2(
                coord_to_gs_fixed4(x, ui.origin_x),
                coord_to_gs_fixed4(y, ui.origin_y),
                0,
            ),
        );
        if custom_alpha {
            let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
        }
    }

    pub fn emit_triangle<const N: usize>(
        pkt: &mut GifPacket<N>,
        ui: &UiContext,
        p0: [f32; 2],
        p1: [f32; 2],
        p2: [f32; 2],
        colors: [Rgba32; 3],
        blend: BlendMode,
    ) {
        let custom_alpha = blend.uses_alpha_blend();
        if custom_alpha {
            let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(blend.alpha_config()));
        }
        let gouraud = colors[0] != colors[1] || colors[1] != colors[2];
        let any_alpha = colors.iter().any(|c| c.a < 0x80);
        let prim = GsPrimConfig {
            gouraud,
            alpha_blend: custom_alpha || any_alpha,
            ..GsPrimConfig::flat(GsPrimType::Triangle)
        };
        let _ = pkt.push_ad(GsReg::Prim, prim.encode());
        for (pt, col) in [p0, p1, p2].iter().zip(colors.iter()) {
            let _ = pkt.push_ad(GsReg::Rgbaq, col.to_gs_rgbaq(1.0));
            let _ = pkt.push_ad(
                GsReg::Xyz2,
                encode_xyz2(
                    coord_to_gs_fixed4(pt[0], ui.origin_x),
                    coord_to_gs_fixed4(pt[1], ui.origin_y),
                    0,
                ),
            );
        }
        if custom_alpha {
            let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
        }
    }

    /// Emits a 4-vertex solid or Gouraud-shaded 2D quad (`corners = [TL, TR, BR, BL]`).
    pub fn emit_quad<const N: usize>(
        pkt: &mut GifPacket<N>,
        ui: &UiContext,
        corners: [[f32; 2]; 4],
        colors: [Rgba32; 4],
        blend: BlendMode,
    ) {
        let custom_alpha = blend.uses_alpha_blend();
        if custom_alpha {
            let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(blend.alpha_config()));
        }
        let gouraud = colors.windows(2).any(|w| w[0] != w[1]);
        let any_alpha = colors.iter().any(|c| c.a < 0x80);
        let prim = GsPrimConfig {
            gouraud,
            alpha_blend: custom_alpha || any_alpha,
            ..GsPrimConfig::flat(GsPrimType::TriangleStrip)
        };
        let _ = pkt.push_ad(GsReg::Prim, prim.encode());
        // Strip order TL(0), TR(1), BL(3), BR(2)
        for idx in [0usize, 1, 3, 2] {
            let _ = pkt.push_ad(GsReg::Rgbaq, colors[idx].to_gs_rgbaq(1.0));
            let _ = pkt.push_ad(
                GsReg::Xyz2,
                encode_xyz2(
                    coord_to_gs_fixed4(corners[idx][0], ui.origin_x),
                    coord_to_gs_fixed4(corners[idx][1], ui.origin_y),
                    0,
                ),
            );
        }
        if custom_alpha {
            let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
        }
    }

    /// Emits a filled (`TriangleFan`) or hollow (`LineStrip`) 2D circle in GS hardware.
    #[allow(clippy::too_many_arguments)]
    pub fn emit_circle<const N: usize>(
        pkt: &mut GifPacket<N>,
        ui: &UiContext,
        cx: f32,
        cy: f32,
        radius: f32,
        segments: usize,
        color: Rgba32,
        filled: bool,
        blend: BlendMode,
    ) {
        let segs = segments.clamp(6, 48);
        let custom_alpha = blend.uses_alpha_blend();
        if custom_alpha {
            let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(blend.alpha_config()));
        }
        let prim = GsPrimConfig {
            alpha_blend: custom_alpha || color.a < 0x80,
            ..GsPrimConfig::flat(if filled {
                GsPrimType::TriangleFan
            } else {
                GsPrimType::LineStrip
            })
        };
        let _ = pkt.push_ad(GsReg::Prim, prim.encode());
        let _ = pkt.push_ad(GsReg::Rgbaq, color.to_gs_rgbaq(1.0));
        if filled {
            let _ = pkt.push_ad(
                GsReg::Xyz2,
                encode_xyz2(
                    coord_to_gs_fixed4(cx, ui.origin_x),
                    coord_to_gs_fixed4(cy, ui.origin_y),
                    0,
                ),
            );
        }
        let step = core::f32::consts::TAU / (segs as f32);
        let cs = cos_f32(step);
        let sn = sin_f32(step);
        let mut rx = radius;
        let mut ry = 0.0f32;
        for i in 0..=segs {
            let (px, py) = if i == 0 || i == segs {
                (cx + radius, cy)
            } else {
                let nx = rx * cs - ry * sn;
                let ny = rx * sn + ry * cs;
                rx = nx;
                ry = ny;
                (cx + rx, cy + ry)
            };
            let _ = pkt.push_ad(
                GsReg::Xyz2,
                encode_xyz2(
                    coord_to_gs_fixed4(px, ui.origin_x),
                    coord_to_gs_fixed4(py, ui.origin_y),
                    0,
                ),
            );
        }
        if custom_alpha {
            let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
        }
    }

    /// Emits a rotated/scaled/filtered/blended 2D textured sprite via GS `TriangleStrip`.
    pub fn emit_transformed_sprite<const N: usize>(
        pkt: &mut GifPacket<N>,
        ui: &UiContext,
        tex: &TextureInfo,
        params: TransformedSprite,
        mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
    ) {
        if pkt.remaining() < 20 {
            flush_if_needed(pkt);
        }
        let [mut u0, mut v0, mut u1, mut v1] = params.uv_rect;
        if params.flip_x {
            core::mem::swap(&mut u0, &mut u1);
        }
        if params.flip_y {
            core::mem::swap(&mut v0, &mut v1);
        }

        let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(params.blend.alpha_config()));
        let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::alpha_greater(0x01).encode());
        let _ = pkt.push_ad(GsReg::Tex0_1, tex.tex0);
        let _ = pkt.push_ad(GsReg::Tex1_1, encode_tex1(params.filter));
        let _ = pkt.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Clamp, ClampMode::Clamp));

        let prim = GsPrimConfig {
            textured: true,
            use_uv: true,
            alpha_blend: params.blend.uses_alpha_blend() || params.tint.a < 0x80,
            ..GsPrimConfig::flat(GsPrimType::TriangleStrip)
        };
        let _ = pkt.push_ad(GsReg::Prim, prim.encode());
        // Convert sRGB 0..=255 tint into GS Modulate 0..=128 scale so WHITE renders at 1.0x brightness.
        let _ = pkt.push_ad(GsReg::Rgbaq, params.tint.to_tint().to_gs_rgbaq(1.0));

        let c = cos_f32(params.angle_rad);
        let s = sin_f32(params.angle_rad);
        let (fu0, fv0, fu1, fv1) = if params.filter == TexFilter::Linear {
            let inset_axis = |a: u16, b: u16| -> (u16, u16) {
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
            let (iu0, iu1) = inset_axis(u0, u1);
            let (iv0, iv1) = inset_axis(v0, v1);
            (iu0, iv0, iu1, iv1)
        } else {
            (
                u0.saturating_mul(16).min(0x3FFF),
                v0.saturating_mul(16).min(0x3FFF),
                u1.saturating_mul(16).min(0x3FFF),
                v1.saturating_mul(16).min(0x3FFF),
            )
        };
        let local = [
            (-params.pivot_x, -params.pivot_y, fu0, fv0),
            (params.w - params.pivot_x, -params.pivot_y, fu1, fv0),
            (-params.pivot_x, params.h - params.pivot_y, fu0, fv1),
            (params.w - params.pivot_x, params.h - params.pivot_y, fu1, fv1),
        ];
        for (lx, ly, u, v) in local {
            let wx = params.x + (lx * c - ly * s);
            let wy = params.y + (lx * s + ly * c);
            let _ = pkt.push_ad(GsReg::Uv, encode_uv_fixed4(u, v));
            let _ = pkt.push_ad(
                GsReg::Xyz2,
                encode_xyz2(
                    coord_to_gs_fixed4(wx, ui.origin_x),
                    coord_to_gs_fixed4(wy, ui.origin_y),
                    0,
                ),
            );
        }
        let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
        let _ = pkt.push_ad(GsReg::Tex1_1, encode_tex1(TexFilter::Nearest));
        let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
    }
}
