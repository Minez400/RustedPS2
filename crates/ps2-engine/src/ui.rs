//! Native PlayStation 2 GS 2D UI Kit (HUD panels, progress bars, lines, gradients, bitmap text, and D-Pad menus).
//! Serves both 3D/2D game HUDs and standalone PS2 homebrew utility apps.

use ps2_formats::Rgba32;
use ps2_gs::tex_regs::{encode_alpha, encode_clamp, AlphaConfig, ClampMode};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_xyz2, GsPrimConfig, GsPrimType, GsReg, GsTestConfig,
};

use crate::custom_font_types::TextAlign;
use crate::font::char_uv_rect;

/// Styling options for the built-in zero-dependency 5x7 PT-BR bitmap font.
#[derive(Clone, Copy, Debug)]
pub struct BuiltinTextStyle {
    pub scale: f32,
    pub align: TextAlign,
    pub color: Rgba32,
    pub shadow: bool,
}

impl Default for BuiltinTextStyle {
    fn default() -> Self {
        Self {
            scale: 1.0,
            align: TextAlign::Left,
            color: Rgba32::WHITE,
            shadow: false,
        }
    }
}

/// Encodes GS `UV` register (`0x03`): `U[0..13]` and `V[16..29]` in 10.4 fixed-point texels.
/// Saturates at `0x3FFF` (`1023.9375`) so `1024px` sprites/atlases never wrap to `0`.
#[inline]
pub const fn encode_uv(u_px: u16, v_px: u16) -> u64 {
    encode_uv_fixed4(u_px.saturating_mul(16), v_px.saturating_mul(16))
}

/// Encodes GS `UV` register (`0x03`) directly from raw 10.4 fixed-point texel coordinates.
#[inline]
pub const fn encode_uv_fixed4(u_fixed4: u16, v_fixed4: u16) -> u64 {
    let u = if u_fixed4 > 0x3FFF { 0x3FFF } else { u_fixed4 } as u64;
    let v = if v_fixed4 > 0x3FFF { 0x3FFF } else { v_fixed4 } as u64;
    u | (v << 16)
}

/// 2D screen-space rectangle in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    #[inline]
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px <= (self.x + self.w) && py <= (self.y + self.h)
    }

    #[inline]
    pub fn intersects(&self, other: Rect) -> bool {
        self.x < other.x + other.w
            && self.x + self.w > other.x
            && self.y < other.y + other.h
            && self.y + self.h > other.y
    }

    #[inline]
    pub fn inset(&self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: (self.w - dx * 2.0).max(0.0),
            h: (self.h - dy * 2.0).max(0.0),
        }
    }

    #[inline]
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    #[inline]
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    #[inline]
    pub fn center(&self) -> [f32; 2] {
        [self.x + self.w * 0.5, self.y + self.h * 0.5]
    }

    /// Returns a rectangle of size `(w, h)` centered inside `parent`.
    #[inline]
    pub fn centered_in(parent: Rect, w: f32, h: f32) -> Self {
        Self {
            x: parent.x + (parent.w - w) * 0.5,
            y: parent.y + (parent.h - h) * 0.5,
            w,
            h,
        }
    }

    /// Splits `self` horizontally into `(top_band, remainder)`.
    #[inline]
    pub fn split_top(&self, height: f32) -> (Self, Self) {
        let h = height.clamp(0.0, self.h);
        (
            Self::new(self.x, self.y, self.w, h),
            Self::new(self.x, self.y + h, self.w, self.h - h),
        )
    }

    /// Splits `self` horizontally into `(remainder, bottom_band)`.
    #[inline]
    pub fn split_bottom(&self, height: f32) -> (Self, Self) {
        let h = height.clamp(0.0, self.h);
        let rem = self.h - h;
        (
            Self::new(self.x, self.y, self.w, rem),
            Self::new(self.x, self.y + rem, self.w, h),
        )
    }
}

/// Immediate-mode 2D GS UI emitter writing zero-allocation `A+D` sprites into a `GifPacket`.
#[derive(Clone, Copy)]
pub struct UiContext {
    pub origin_x: f32,
    pub origin_y: f32,
    pub text_bilinear: bool,
}

impl UiContext {
    pub const fn new(screen_w: f32, screen_h: f32) -> Self {
        Self {
            origin_x: 2048.0 - (screen_w * 0.5),
            origin_y: 2048.0 - (screen_h * 0.5),
            text_bilinear: false,
        }
    }

    /// Configures GS state for 2D overlay rendering (alpha blend enabled, Z-test ALWAYS).
    pub fn begin_overlay<const N: usize>(&self, pkt: &mut GifPacket<N>) {
        let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
        let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
    }

    /// Draws a solid or translucent 2D rectangle via a single GS Sprite primitive.
    pub fn draw_rect<const N: usize>(&self, pkt: &mut GifPacket<N>, rect: Rect, color: Rgba32) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let prim = GsPrimConfig {
            alpha_blend: color.a < 0x80,
            ..GsPrimConfig::flat(GsPrimType::Sprite)
        };
        let _ = pkt.push_ad(GsReg::Prim, prim.encode());
        let _ = pkt.push_ad(GsReg::Rgbaq, color.to_gs_rgbaq(1.0));
        let _ = pkt.push_ad(
            GsReg::Xyz2,
            encode_xyz2(
                coord_to_gs_fixed4(rect.x, self.origin_x),
                coord_to_gs_fixed4(rect.y, self.origin_y),
                0,
            ),
        );
        let _ = pkt.push_ad(
            GsReg::Xyz2,
            encode_xyz2(
                coord_to_gs_fixed4(rect.x + rect.w, self.origin_x),
                coord_to_gs_fixed4(rect.y + rect.h, self.origin_y),
                0,
            ),
        );
    }

    /// Draws a 2D line segment using a hardware GS `Line` primitive.
    pub fn draw_line<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: Rgba32,
    ) {
        let prim = GsPrimConfig {
            alpha_blend: color.a < 0x80,
            ..GsPrimConfig::flat(GsPrimType::Line)
        };
        let _ = pkt.push_ad(GsReg::Prim, prim.encode());
        let _ = pkt.push_ad(GsReg::Rgbaq, color.to_gs_rgbaq(1.0));
        let _ = pkt.push_ad(
            GsReg::Xyz2,
            encode_xyz2(
                coord_to_gs_fixed4(x0, self.origin_x),
                coord_to_gs_fixed4(y0, self.origin_y),
                0,
            ),
        );
        let _ = pkt.push_ad(
            GsReg::Xyz2,
            encode_xyz2(
                coord_to_gs_fixed4(x1, self.origin_x),
                coord_to_gs_fixed4(y1, self.origin_y),
                0,
            ),
        );
    }

    /// Draws a hollow rectangle border without corner overdraw (clean even with translucent borders).
    pub fn draw_rect_outline<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        rect: Rect,
        thickness: f32,
        color: Rgba32,
    ) {
        if rect.w <= 0.0 || rect.h <= 0.0 || thickness <= 0.0 {
            return;
        }
        let t = thickness.min(rect.w * 0.5).min(rect.h * 0.5);
        // Top & bottom full-width edges
        self.draw_rect(pkt, Rect::new(rect.x, rect.y, rect.w, t), color);
        if rect.h > t {
            self.draw_rect(pkt, Rect::new(rect.x, rect.y + rect.h - t, rect.w, t), color);
        }
        // Left & right inner edges (excluding corners to avoid double alpha blending)
        let inner_h = rect.h - (t * 2.0);
        if inner_h > 0.0 {
            self.draw_rect(pkt, Rect::new(rect.x, rect.y + t, t, inner_h), color);
            if rect.w > t {
                self.draw_rect(
                    pkt,
                    Rect::new(rect.x + rect.w - t, rect.y + t, t, inner_h),
                    color,
                );
            }
        }
    }

    /// Draws a vertically Gouraud-shaded 2D rectangle using a hardware GS `TriangleStrip`.
    pub fn draw_gradient_rect<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        rect: Rect,
        top: Rgba32,
        bottom: Rgba32,
    ) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let prim = GsPrimConfig {
            alpha_blend: top.a < 0x80 || bottom.a < 0x80,
            ..GsPrimConfig::gouraud(GsPrimType::TriangleStrip)
        };
        let x0 = coord_to_gs_fixed4(rect.x, self.origin_x);
        let x1 = coord_to_gs_fixed4(rect.x + rect.w, self.origin_x);
        let y0 = coord_to_gs_fixed4(rect.y, self.origin_y);
        let y1 = coord_to_gs_fixed4(rect.y + rect.h, self.origin_y);
        let top_c = top.to_gs_rgbaq(1.0);
        let bot_c = bottom.to_gs_rgbaq(1.0);

        let _ = pkt.push_ad(GsReg::Prim, prim.encode());
        let _ = pkt.push_ad(GsReg::Rgbaq, top_c);
        let _ = pkt.push_ad(GsReg::Xyz2, encode_xyz2(x0, y0, 0));
        let _ = pkt.push_ad(GsReg::Rgbaq, top_c);
        let _ = pkt.push_ad(GsReg::Xyz2, encode_xyz2(x1, y0, 0));
        let _ = pkt.push_ad(GsReg::Rgbaq, bot_c);
        let _ = pkt.push_ad(GsReg::Xyz2, encode_xyz2(x0, y1, 0));
        let _ = pkt.push_ad(GsReg::Rgbaq, bot_c);
        let _ = pkt.push_ad(GsReg::Xyz2, encode_xyz2(x1, y1, 0));
    }

    /// Draws a framed UI panel with background fill and a clean 2-pixel border (no corner overdraw).
    pub fn draw_panel<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        rect: Rect,
        bg: Rgba32,
        border: Rgba32,
    ) {
        self.draw_rect(pkt, rect, bg);
        self.draw_rect_outline(pkt, rect, 2.0, border);
    }

    /// Draws a horizontal progress / CPU budget bar (`ratio` clamped to `0.0..=1.0`).
    pub fn draw_progress_bar<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        rect: Rect,
        ratio: f32,
        bg: Rgba32,
        fill: Rgba32,
    ) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        self.draw_rect(pkt, rect, bg);
        let fill_w = (rect.w - 4.0).max(0.0) * ratio.clamp(0.0, 1.0);
        if fill_w > 0.5 {
            self.draw_rect(
                pkt,
                Rect::new(rect.x + 2.0, rect.y + 2.0, fill_w, (rect.h - 4.0).max(1.0)),
                fill,
            );
        }
    }

    /// Draws crisp bitmap text using the baked 128x64 `PSMT8` font atlas (`1 GS Sprite per char`).
    pub fn draw_text<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        font_tex0_bits: u64,
        pos: [f32; 2],
        scale: f32,
        color: Rgba32,
        text: &str,
    ) {
        self.draw_text_batched(
            pkt,
            font_tex0_bits,
            pos,
            BuiltinTextStyle {
                scale,
                align: TextAlign::Left,
                color,
                shadow: false,
            },
            text,
            |_| {},
        );
    }

    /// Draws UTF-8 PT-BR 5x7 bitmap text with alignment, drop shadow, and packet-overflow flushing.
    pub fn draw_text_batched<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        font_tex0_bits: u64,
        pos: [f32; 2],
        style: BuiltinTextStyle,
        text: &str,
        mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
    ) {
        if style.shadow {
            let shadow_col = Rgba32::new(0, 0, 0, (style.color.a / 2).max(0x38));
            let offset = if style.scale > 1.0 { style.scale } else { 1.0 };
            self.emit_builtin_text_pass(
                pkt,
                font_tex0_bits,
                [pos[0] + offset, pos[1] + offset],
                BuiltinTextStyle {
                    color: shadow_col,
                    shadow: false,
                    ..style
                },
                text,
                &mut flush_if_needed,
            );
        }
        self.emit_builtin_text_pass(
            pkt,
            font_tex0_bits,
            pos,
            style,
            text,
            &mut flush_if_needed,
        );
    }

    /// Draws outlined 5x7 bitmap text (4 cardinal outline passes + 1 fill pass) while issuing
    /// the GS font state setup (`Alpha1`/`Test1`/`Tex0_1`/`Tex1_1`/`Clamp1`/`Prim`) only once.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_outlined_batched<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        font_tex0_bits: u64,
        pos: [f32; 2],
        scale: f32,
        color: Rgba32,
        outline_color: Rgba32,
        align: TextAlign,
        text: &str,
        mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
    ) {
        let needs_blend = color.a < 0x80 || outline_color.a < 0x80;
        let setup_state = |p: &mut GifPacket<N>, col: Rgba32| {
            let _ = p.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
            let _ = p.push_ad(GsReg::Test1, GsTestConfig::alpha_greater(0x01).encode());
            let _ = p.push_ad(GsReg::Tex0_1, font_tex0_bits);
            let filt = u64::from(self.text_bilinear);
            let _ = p.push_ad(GsReg::Tex1_1, 1u64 | (filt << 5) | (filt << 6));
            let _ = p.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Clamp, ClampMode::Clamp));
            let text_prim = GsPrimConfig {
                textured: true,
                use_uv: true,
                alpha_blend: needs_blend,
                ..GsPrimConfig::flat(GsPrimType::Sprite)
            };
            let _ = p.push_ad(GsReg::Prim, text_prim.encode());
            // Auto-convert sRGB 0..=255 -> GS Modulate 0..=128 so WHITE is 1.0x and GRAY != WHITE.
            let _ = p.push_ad(GsReg::Rgbaq, col.to_tint().to_gs_rgbaq(1.0));
        };
        if pkt.remaining() < 12 {
            flush_if_needed(pkt);
        }
        setup_state(pkt, outline_color);

        let d = scale.max(1.0);
        for (ox, oy) in [(-d, 0.0), (d, 0.0), (0.0, -d), (0.0, d)] {
            self.emit_builtin_text_glyphs(
                pkt,
                [pos[0] + ox, pos[1] + oy],
                scale,
                align,
                outline_color,
                text,
                &setup_state,
                &mut flush_if_needed,
            );
        }
        if pkt.remaining() < 8 {
            flush_if_needed(pkt);
            setup_state(pkt, color);
        } else {
            let _ = pkt.push_ad(GsReg::Rgbaq, color.to_tint().to_gs_rgbaq(1.0));
        }
        self.emit_builtin_text_glyphs(
            pkt,
            pos,
            scale,
            align,
            color,
            text,
            &setup_state,
            &mut flush_if_needed,
        );
        if pkt.remaining() < 2 {
            flush_if_needed(pkt);
        }
        let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
    }

    fn emit_builtin_text_pass<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        font_tex0_bits: u64,
        pos: [f32; 2],
        style: BuiltinTextStyle,
        text: &str,
        flush_if_needed: &mut impl FnMut(&mut GifPacket<N>),
    ) {
        let setup_state = |p: &mut GifPacket<N>, col: Rgba32| {
            let _ = p.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
            let _ = p.push_ad(GsReg::Test1, GsTestConfig::alpha_greater(0x01).encode());
            let _ = p.push_ad(GsReg::Tex0_1, font_tex0_bits);
            // LCM=1, MXL=0, MMAG/MMIN selectable (Nearest default for crisp 5x7 font, Linear optional)
            let filt = u64::from(self.text_bilinear);
            let _ = p.push_ad(GsReg::Tex1_1, 1u64 | (filt << 5) | (filt << 6));
            let _ = p.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Clamp, ClampMode::Clamp));
            let text_prim = GsPrimConfig {
                textured: true,
                use_uv: true,
                alpha_blend: col.a < 0x80,
                ..GsPrimConfig::flat(GsPrimType::Sprite)
            };
            let _ = p.push_ad(GsReg::Prim, text_prim.encode());
            let _ = p.push_ad(GsReg::Rgbaq, col.to_tint().to_gs_rgbaq(1.0));
        };
        if pkt.remaining() < 12 {
            flush_if_needed(pkt);
        }
        setup_state(pkt, style.color);
        self.emit_builtin_text_glyphs(
            pkt,
            pos,
            style.scale,
            style.align,
            style.color,
            text,
            &setup_state,
            flush_if_needed,
        );
        if pkt.remaining() < 2 {
            flush_if_needed(pkt);
        }
        let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_builtin_text_glyphs<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        pos: [f32; 2],
        scale: f32,
        align: TextAlign,
        color: Rgba32,
        text: &str,
        setup_state: &impl Fn(&mut GifPacket<N>, Rgba32),
        flush_if_needed: &mut impl FnMut(&mut GifPacket<N>),
    ) {
        let step_x = 6.0 * scale;
        let line_h = 10.0 * scale;
        let glyph_w = 8.0 * scale;
        let glyph_h = 8.0 * scale;
        let mut cursor_y = pos[1];

        for line in text.split('\n') {
            let mut cursor_x = match align {
                TextAlign::Left => pos[0],
                TextAlign::Center => pos[0] - (line.chars().count() as f32) * step_x * 0.5,
                TextAlign::Right => pos[0] - (line.chars().count() as f32) * step_x,
            };

            for ch in line.chars() {
                if ch == ' ' {
                    cursor_x += step_x;
                    continue;
                }
                if pkt.remaining() < 8 {
                    flush_if_needed(pkt);
                    setup_state(pkt, color);
                }
                let (u0, v0, u1, v1) = char_uv_rect(ch);
                let _ = pkt.push_ad(GsReg::Uv, encode_uv(u0, v0));
                let _ = pkt.push_ad(
                    GsReg::Xyz2,
                    encode_xyz2(
                        coord_to_gs_fixed4(cursor_x, self.origin_x),
                        coord_to_gs_fixed4(cursor_y, self.origin_y),
                        0,
                    ),
                );
                let _ = pkt.push_ad(GsReg::Uv, encode_uv(u1, v1));
                let _ = pkt.push_ad(
                    GsReg::Xyz2,
                    encode_xyz2(
                        coord_to_gs_fixed4(cursor_x + glyph_w, self.origin_x),
                        coord_to_gs_fixed4(cursor_y + glyph_h, self.origin_y),
                        0,
                    ),
                );
                cursor_x += step_x;
            }
            cursor_y += line_h;
        }
    }
}

pub use crate::menu::{MenuAction, MenuState};