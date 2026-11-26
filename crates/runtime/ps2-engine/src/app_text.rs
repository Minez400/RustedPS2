//! Font loading, UTF-8 / shadow typography, built-in 5x7 text, and diagnostic debug overlay.

use core::fmt::Arguments;

use ps2_formats::{fnv1a_64, AssetKind, Rgba32};

use crate::app::Ps2App;
use crate::asset_loader::lookup_asset_by_hash;
use crate::custom_font::{FontDrawDesc, FontError, FontHandle, TextAlign, TextStyle};
use crate::fmt_stack::format_stack;
use crate::layers::{Layer, LayerCmd};
use crate::overlay::{draw_debug_overlay_flushed, OverlayFrameInfo};
use crate::ui::{BuiltinTextStyle, Rect};

impl Ps2App {
    /// Loads a pre-cooked `.ps2font` by virtual path (e.g. `"pixel.ttf"`) from mounted `.rpak`.
    pub fn load_font(&mut self, name: &str) -> Result<FontHandle, FontError> {
        let hash = fnv1a_64(name);
        if let Some(existing) = self.fonts.find_by_hash(hash) {
            return Ok(existing);
        }
        let (bytes, _) = lookup_asset_by_hash(self.rpak_bytes, hash, Some(AssetKind::Font))
            .map_err(|_| FontError::NotFound)?;
        self.fonts.load_ps2font_by_hash(
            hash,
            bytes,
            true,
            &mut self.textures,
            &mut self.vram,
            &mut self.staging.cube_clut,
        )
    }

    pub fn load_font_bytes(&mut self, name: &str, ps2font_bytes: &[u8]) -> Result<FontHandle, FontError> {
        self.fonts.load_ps2font_bytes(
            name,
            ps2font_bytes,
            false,
            &mut self.textures,
            &mut self.vram,
            &mut self.staging.cube_clut,
        )
    }

    pub fn load_font_pinned(&mut self, name: &str, ps2font_bytes: &[u8]) -> Result<FontHandle, FontError> {
        self.fonts.load_ps2font_bytes(
            name,
            ps2font_bytes,
            true,
            &mut self.textures,
            &mut self.vram,
            &mut self.staging.cube_clut,
        )
    }

    #[inline]
    pub fn measure_text(&self, font: FontHandle, scale: f32, msg: &str) -> (f32, f32) {
        self.fonts.measure(font, scale, msg)
    }

    pub fn draw_font_text(
        &mut self,
        font: FontHandle,
        x: f32,
        y: f32,
        scale: f32,
        color: Rgba32,
        msg: &str,
    ) {
        self.draw_font_text_styled(
            font,
            x,
            y,
            TextStyle {
                scale,
                align: TextAlign::Left,
                color,
                shadow: false,
            },
            msg,
        );
    }

    pub fn draw_font_text_styled(
        &mut self,
        font: FontHandle,
        x: f32,
        y: f32,
        style: TextStyle,
        msg: &str,
    ) {
        if self.queue_text_if_layered(font, x, y, style, msg) {
            return;
        }
        if !self.layers.is_visible(self.layers.active_layer()) {
            return;
        }
        self.emit_text_immediate(font, x, y, style, msg);
    }

    pub(crate) fn emit_text_immediate(
        &mut self,
        font: FontHandle,
        x: f32,
        y: f32,
        style: TextStyle,
        msg: &str,
    ) {
        self.ensure_overlay();
        if font == FontHandle::DEFAULT {
            self.ui.draw_text_batched(
                &mut self.pkt,
                self.font_tex0,
                [x, y],
                BuiltinTextStyle {
                    scale: style.scale,
                    align: style.align,
                    color: style.color,
                    shadow: style.shadow,
                },
                msg,
                Self::flush_gif_if_needed,
            );
            return;
        }
        if style.shadow {
            let shadow_col = Rgba32::new(0, 0, 0, (style.color.a / 2).max(0x20));
            self.fonts.emit_text(
                &mut self.pkt,
                &self.ui,
                &self.textures,
                self.font_tex0,
                FontDrawDesc {
                    handle: font,
                    x: x + 2.0 * style.scale,
                    y: y + 2.0 * style.scale,
                    scale: style.scale,
                    align: style.align,
                    color: shadow_col,
                    text: msg,
                },
                Self::flush_gif_if_needed,
            );
        }
        self.fonts.emit_text(
            &mut self.pkt,
            &self.ui,
            &self.textures,
            self.font_tex0,
            FontDrawDesc {
                handle: font,
                x,
                y,
                scale: style.scale,
                align: style.align,
                color: style.color,
                text: msg,
            },
            Self::flush_gif_if_needed,
        );
    }

    pub fn draw_font_text_shadow(
        &mut self,
        font: FontHandle,
        x: f32,
        y: f32,
        color: Rgba32,
        msg: &str,
    ) {
        self.draw_font_text_styled(
            font,
            x,
            y,
            TextStyle {
                color,
                shadow: true,
                ..TextStyle::default()
            },
            msg,
        );
    }

    pub fn draw_font_text_fmt(
        &mut self,
        font: FontHandle,
        x: f32,
        y: f32,
        color: Rgba32,
        args: Arguments<'_>,
    ) {
        let formatted = format_stack::<192>(args);
        self.draw_font_text(font, x, y, 1.0, color, formatted.as_str());
    }

    pub fn text(&mut self, x: f32, y: f32, color: Rgba32, msg: &str) {
        self.draw_font_text_styled(
            FontHandle::DEFAULT,
            x,
            y,
            TextStyle {
                color,
                ..TextStyle::default()
            },
            msg,
        );
    }

    pub fn text_fmt(&mut self, x: f32, y: f32, color: Rgba32, args: Arguments<'_>) {
        let formatted = format_stack::<192>(args);
        self.text(x, y, color, formatted.as_str());
    }

    pub fn draw_rect_2d(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba32) {
        if self.layers_enabled {
            let layer = self.layers.active_layer();
            self.layers
                .push(layer, LayerCmd::Rect { x, y, w, h, color });
            return;
        }
        if !self.layers.is_visible(self.layers.active_layer()) {
            return;
        }
        self.ensure_overlay();
        self.ui.draw_rect(&mut self.pkt, Rect::new(x, y, w, h), color);
    }

    pub fn draw_panel_2d(&mut self, x: f32, y: f32, w: f32, h: f32, bg: Rgba32, border: Rgba32) {
        if self.layers_enabled {
            let layer = self.layers.active_layer();
            self.layers.push(
                layer,
                LayerCmd::Panel {
                    x,
                    y,
                    w,
                    h,
                    bg,
                    border,
                },
            );
            return;
        }
        if !self.layers.is_visible(self.layers.active_layer()) {
            return;
        }
        self.ensure_overlay();
        self.ui
            .draw_panel(&mut self.pkt, Rect::new(x, y, w, h), bg, border);
    }

    pub fn draw_progress_bar_2d(
        &mut self,
        rect: Rect,
        ratio: f32,
        bg: Rgba32,
        fill: Rgba32,
    ) {
        if self.layers_enabled {
            let layer = self.layers.active_layer();
            self.layers.push(
                layer,
                LayerCmd::ProgressBar {
                    x: rect.x,
                    y: rect.y,
                    w: rect.w,
                    h: rect.h,
                    ratio,
                    bg,
                    fill,
                },
            );
            return;
        }
        if !self.layers.is_visible(self.layers.active_layer()) {
            return;
        }
        self.ensure_overlay();
        self.ui
            .draw_progress_bar(&mut self.pkt, rect, ratio, bg, fill);
    }

    pub fn debug_line_fmt(&mut self, args: Arguments<'_>) {
        if self.debug_line_count < self.debug_lines.len() {
            self.debug_lines[self.debug_line_count] = format_stack::<96>(args);
            self.debug_line_count += 1;
        }
    }

    /// Renders a Pyrite64-style diagnostic HUD strip with FPS, frame time, resolution, EE RAM & VRAM free.
    pub fn debug_overlay(&mut self) {
        if self.layers_enabled {
            self.layers.push(Layer::Debug, LayerCmd::DebugOverlay);
            return;
        }
        if !self.layers.is_visible(Layer::Debug) {
            return;
        }
        self.ensure_overlay();
        let snap = self.fps.snapshot();
        let mem = self.memory_stats();
        let alive = self.world.alive_count();
        draw_debug_overlay_flushed(
            &mut self.pkt,
            &self.ui,
            OverlayFrameInfo {
                font_tex0: self.font_tex0,
                resolution: self.resolution,
                fps: snap,
                mem,
                alive_entities: alive,
                extra_lines: &self.debug_lines[..self.debug_line_count],
            },
            Self::flush_gif_if_needed,
        );
    }
}
