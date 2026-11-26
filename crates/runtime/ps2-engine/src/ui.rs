//! Native PlayStation 2 GS 2D UI Kit (HUD panels, progress bars, bitmap text, and D-Pad menus).
//! Serves both 3D/2D game HUDs and standalone PS2 homebrew utility apps.

use ps2_formats::Rgba32;
use ps2_gs::tex_regs::{encode_alpha, encode_clamp, AlphaConfig, ClampMode};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_xyz2, GsPrimConfig, GsPrimType, GsReg, GsTestConfig,
};
use ps2_io::pad::{PadButtons, PadState};

use crate::font::glyph_uv_rect;

/// Encodes GS `UV` register (`0x03`): `U[0..13]` and `V[16..29]` in 10.4 fixed-point texels.
#[inline]
pub const fn encode_uv(u_px: u16, v_px: u16) -> u64 {
    let u_fixed = ((u_px as u64) << 4) & 0x3FFF;
    let v_fixed = ((v_px as u64) << 4) & 0x3FFF;
    u_fixed | (v_fixed << 16)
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
}

/// Immediate-mode 2D GS UI emitter writing zero-allocation `A+D` sprites into a `GifPacket`.
pub struct UiContext {
    pub origin_x: f32,
    pub origin_y: f32,
}

impl UiContext {
    pub const fn new(screen_w: f32, screen_h: f32) -> Self {
        Self {
            origin_x: 2048.0 - (screen_w * 0.5),
            origin_y: 2048.0 - (screen_h * 0.5),
        }
    }

    /// Configures GS state for 2D overlay rendering (alpha blend enabled, Z-test ALWAYS).
    pub fn begin_overlay<const N: usize>(&self, pkt: &mut GifPacket<N>) {
        let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
        let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
    }

    /// Draws a solid or translucent 2D rectangle via a single GS Sprite primitive.
    pub fn draw_rect<const N: usize>(&self, pkt: &mut GifPacket<N>, rect: Rect, color: Rgba32) {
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

    /// Draws a framed UI panel with background fill and a 2-pixel border.
    pub fn draw_panel<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        rect: Rect,
        bg: Rgba32,
        border: Rgba32,
    ) {
        self.draw_rect(pkt, rect, bg);
        self.draw_rect(pkt, Rect::new(rect.x, rect.y, rect.w, 2.0), border);
        self.draw_rect(pkt, Rect::new(rect.x, rect.y + rect.h - 2.0, rect.w, 2.0), border);
        self.draw_rect(pkt, Rect::new(rect.x, rect.y, 2.0, rect.h), border);
        self.draw_rect(pkt, Rect::new(rect.x + rect.w - 2.0, rect.y, 2.0, rect.h), border);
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
        // Alpha-test ATST=6 (GREATER) discards transparent texels (`A <= 0x01`) while keeping lit glyph pixels
        let alpha_cutout = GsTestConfig::alpha_greater(0x01);
        let _ = pkt.push_ad(GsReg::Test1, alpha_cutout.encode());
        let _ = pkt.push_ad(GsReg::Tex0_1, font_tex0_bits);
        let _ = pkt.push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Clamp, ClampMode::Clamp));

        let text_prim = GsPrimConfig {
            textured: true,
            use_uv: true,
            ..GsPrimConfig::flat(GsPrimType::Sprite)
        };
        let _ = pkt.push_ad(GsReg::Prim, text_prim.encode());
        let _ = pkt.push_ad(GsReg::Rgbaq, color.to_gs_rgbaq(1.0));

        let step_x = 6.0 * scale;
        let line_h = 10.0 * scale;
        let glyph_w = 8.0 * scale;
        let glyph_h = 8.0 * scale;
        let mut cursor_x = pos[0];
        let mut cursor_y = pos[1];

        for b in text.bytes() {
            if b == b'\n' {
                cursor_x = pos[0];
                cursor_y += line_h;
                continue;
            }
            if b == b' ' {
                cursor_x += step_x;
                continue;
            }
            let (u0, v0, u1, v1) = glyph_uv_rect(b);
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

        // Restore overlay test state
        let _ = pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
    }
}

/// D-Pad menu navigation action returned by `MenuState::update`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    None,
    Moved(usize),
    Confirmed(usize),
    Cancelled,
}

/// Reusable D-Pad menu controller for PS2 pause menus and homebrew apps.
#[derive(Clone, Copy, Debug)]
pub struct MenuState {
    selected: usize,
    item_count: usize,
}

impl MenuState {
    pub const fn new(item_count: usize) -> Self {
        Self {
            selected: 0,
            item_count,
        }
    }

    #[inline]
    pub const fn selected(&self) -> usize {
        self.selected
    }

    pub fn update(&mut self, pad: &PadState) -> MenuAction {
        if self.item_count == 0 {
            return MenuAction::None;
        }
        if pad.just_pressed(PadButtons::DOWN) {
            self.selected = (self.selected + 1) % self.item_count;
            return MenuAction::Moved(self.selected);
        }
        if pad.just_pressed(PadButtons::UP) {
            self.selected = if self.selected == 0 {
                self.item_count - 1
            } else {
                self.selected - 1
            };
            return MenuAction::Moved(self.selected);
        }
        if pad.just_pressed(PadButtons::CROSS) || pad.just_pressed(PadButtons::START) {
            return MenuAction::Confirmed(self.selected);
        }
        if pad.just_pressed(PadButtons::CIRCLE) {
            return MenuAction::Cancelled;
        }
        MenuAction::None
    }
}
