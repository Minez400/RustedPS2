//! Deferred & visibility-controlled 8-layer rendering integration for `Ps2App`.

use crate::app::Ps2App;
use crate::custom_font::FontHandle;
use crate::ecs::EntityId;
use crate::layers::{Layer, LayerCmd};
use crate::overlay::{draw_debug_overlay_flushed, OverlayFrameInfo};
use crate::sprite::{emit_nine_slice_flushed, emit_sprite_quad_cached};
use crate::ui::Rect;
use crate::world_renderer::{render_world_3d_ex, WorldPassDesc};

impl Ps2App {
    /// Enables or disables automatic frame-end sorting across `Layer 0..=7`.
    #[inline]
    pub fn enable_layers(&mut self, enabled: bool) {
        self.layers_enabled = enabled;
    }

    #[inline]
    pub const fn layers_enabled(&self) -> bool {
        self.layers_enabled
    }

    #[inline]
    pub fn set_layer(&mut self, layer: Layer) {
        self.layers.set_active_layer(layer);
    }

    #[inline]
    pub const fn current_layer(&self) -> Layer {
        self.layers.active_layer()
    }

    #[inline]
    pub const fn dropped_layer_cmds(&self) -> usize {
        self.layers.dropped_count()
    }

    #[inline]
    pub fn set_layer_visible(&mut self, layer: Layer, visible: bool) {
        self.layers.set_visible(layer, visible);
        self.world.set_layer_visible(layer as u8, visible);
    }

    #[inline]
    pub const fn is_layer_visible(&self, layer: Layer) -> bool {
        self.layers.is_visible(layer)
    }

    #[inline]
    pub fn set_entity_layer(&mut self, id: EntityId, layer: Layer) {
        self.world.set_entity_layer(id, layer as u8);
    }

    #[inline]
    pub fn entity_layer(&self, id: EntityId) -> Layer {
        Layer::from_u8(self.world.entity_layer(id).unwrap_or(1))
    }

    #[inline]
    pub fn set_collision_mask(&mut self, id: EntityId, mask: u8) {
        self.world.set_collision_mask(id, mask);
    }

    #[inline]
    pub fn entities_collide_layers(&self, a: EntityId, b: EntityId) -> bool {
        self.world.entities_collide_layers(a, b)
    }

    #[inline]
    pub fn entities_collide_layers_mutual(&self, a: EntityId, b: EntityId) -> bool {
        self.world.entities_collide_layers_mutual(a, b)
    }

    /// Executes `f` while temporarily selecting `layer`, then restores the previous active layer.
    pub fn on_layer(&mut self, layer: Layer, f: impl FnOnce(&mut Self)) {
        let prev = self.layers.active_layer();
        self.layers.set_active_layer(layer);
        f(self);
        self.layers.set_active_layer(prev);
    }

    pub(crate) fn queue_text_if_layered(
        &mut self,
        font: FontHandle,
        x: f32,
        y: f32,
        style: crate::custom_font::TextStyle,
        msg: &str,
    ) -> bool {
        if !self.layers_enabled {
            return false;
        }
        let layer = self.layers.active_layer();
        self.layers.push_text(layer, font, x, y, style, msg);
        true
    }

    /// Flushes all queued 2D/3D/HUD commands in strict ascending hardware order (`0 -> 7`).
    pub fn flush_layers(&mut self) {
        let count = self.layers.len();
        if count == 0 {
            return;
        }
        let (w, h) = self.active_viewport();
        self.world.flush_dirty_transforms();

        for layer in Layer::ALL {
            if !self.layers.is_visible(layer) {
                continue;
            }
            for i in 0..count {
                if self.layers.slot_layer(i) != Some(layer) {
                    continue;
                }
                let Some(slot) = self.layers.slot(i) else {
                    break;
                };
                match slot.cmd {
                    LayerCmd::Empty => {}
                    LayerCmd::Rect { x, y, w: rw, h: rh, color } => {
                        self.ensure_overlay();
                        self.ui.draw_rect(&mut self.pkt, Rect::new(x, y, rw, rh), color);
                    }
                    LayerCmd::RectOutline {
                        x,
                        y,
                        w: rw,
                        h: rh,
                        thickness,
                        color,
                    } => {
                        self.ensure_overlay();
                        self.ui.draw_rect_outline(
                            &mut self.pkt,
                            Rect::new(x, y, rw, rh),
                            thickness,
                            color,
                        );
                    }
                    LayerCmd::GradientRect {
                        x,
                        y,
                        w: rw,
                        h: rh,
                        top,
                        bottom,
                    } => {
                        self.ensure_overlay();
                        self.ui.draw_gradient_rect(
                            &mut self.pkt,
                            Rect::new(x, y, rw, rh),
                            top,
                            bottom,
                        );
                    }
                    LayerCmd::Line { x0, y0, x1, y1, color } => {
                        self.ensure_overlay();
                        self.ui.draw_line(&mut self.pkt, x0, y0, x1, y1, color);
                    }
                    LayerCmd::Panel { x, y, w: pw, h: ph, bg, border } => {
                        self.ensure_overlay();
                        self.ui.draw_panel(&mut self.pkt, Rect::new(x, y, pw, ph), bg, border);
                    }
                    LayerCmd::ProgressBar { x, y, w: bw, h: bh, ratio, bg, fill } => {
                        self.ensure_overlay();
                        self.ui
                            .draw_progress_bar(&mut self.pkt, Rect::new(x, y, bw, bh), ratio, bg, fill);
                    }
                    LayerCmd::Sprite { tex, params } => {
                        self.ensure_overlay_base();
                        let info = self.textures.resolve_or_fallback(tex);
                        emit_sprite_quad_cached(
                            &mut self.pkt,
                            &self.ui,
                            &info,
                            params,
                            &mut self.sprite_cache,
                            Self::flush_gif_if_needed,
                        );
                    }
                    LayerCmd::NineSlice { tex, rect } => {
                        self.ensure_overlay();
                        let info = self.textures.resolve_or_fallback(tex);
                        emit_nine_slice_flushed(
                            &mut self.pkt,
                            &self.ui,
                            &info,
                            rect,
                            Self::flush_gif_if_needed,
                        );
                    }
                    LayerCmd::Text { font, x, y, style, text_off, text_len } => {
                        self.ensure_overlay();
                        let mut tmp = [0u8; 96];
                        let s = self.layers.text_slice(text_off, text_len);
                        let n = s.len().min(tmp.len());
                        tmp[..n].copy_from_slice(&s.as_bytes()[..n]);
                        let msg_str = core::str::from_utf8(&tmp[..n]).unwrap_or("");
                        self.emit_text_immediate(font, x, y, style, msg_str);
                    }
                    LayerCmd::Mesh { handle, tex, pos, rot, scale, tint } => {
                        self.prepare_3d_pass();
                        self.emit_mesh_immediate(handle, tex, pos, rot, scale, tint);
                    }
                    LayerCmd::WorldLayer(w_layer) => {
                        self.prepare_3d_pass();
                        let textures = &self.textures;
                        render_world_3d_ex(
                            &mut self.pkt,
                            &self.world,
                            &self.camera,
                            &self.ui,
                            WorldPassDesc {
                                screen_w: w as f32,
                                screen_h: h as f32,
                                default_tex0: self.default_cube_tex0,
                                zbp: self.zbp,
                                zb_psm: self.depth.zb_psm(),
                                bilinear: true,
                            },
                            Some(w_layer),
                            &mut self.render_stats,
                            |handle| textures.resolve_or_fallback(handle).tex0,
                            Self::flush_gif_if_needed,
                        );
                    }
                    LayerCmd::Debug3d => {
                        self.prepare_3d_pass();
                        if self.debug_3d.show_colliders {
                            self.debug_3d.push_world_colliders(&self.world);
                        }
                        if !self.debug_3d.is_empty() {
                            self.debug_3d.emit_3d(
                                &mut self.pkt,
                                &self.camera,
                                &self.ui,
                                w as f32,
                                h as f32,
                                self.depth.zb_psm(),
                                Self::flush_gif_if_needed,
                            );
                        }
                    }
                    LayerCmd::DebugOverlay => {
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
                                render_stats: self.render_stats,
                                extra_lines: &self.debug_lines[..self.debug_line_count],
                            },
                            Self::flush_gif_if_needed,
                        );
                    }
                }
            }
        }
        self.layers.clear();
    }
}