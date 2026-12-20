//! Frame lifecycle, entity convenience helpers, 3D world pass, and 2D overlay state transitions on [`Ps2App`].

use ps2_formats::{fnv1a_64, Rgba32};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{encode_zbuf, GsReg, GsTestConfig};
use ps2_vu::math::Vec4;

use crate::app::Ps2App;
use crate::ecs::{EntityId, MeshComponent};
use crate::layers::{Layer, LayerCmd};
use crate::material::Material;
use crate::primitives3d::PrimitiveKind;
use crate::ui::Rect;
use crate::world_renderer::{
    emit_frame_begin, render_world_3d_ex, FrameTargetDesc, RenderStats, WorldPassDesc,
};

impl Ps2App {
    pub fn spawn_cube(&mut self, pos: [f32; 3], scale: f32, tint: Rgba32) -> Option<EntityId> {
        self.spawn_primitive(pos, [scale, scale, scale], PrimitiveKind::Cube, tint, Material::Solid)
    }

    pub fn spawn_primitive(
        &mut self,
        pos: [f32; 3],
        scale_xyz: [f32; 3],
        primitive: PrimitiveKind,
        tint: Rgba32,
        material: Material,
    ) -> Option<EntityId> {
        let id = self
            .world
            .spawn(
                Vec4::point(pos[0], pos[1], pos[2]),
                [0.0, 0.0, 0.0],
                1.0,
                primitive.base_radius(),
                Some(MeshComponent {
                    mesh_hash: fnv1a_64("builtin_primitive"),
                    tex_hash: fnv1a_64("builtin_tile"),
                    tint,
                    visible: true,
                }),
            )
            .ok()?;
        self.world.set_scale_xyz(id, scale_xyz);
        self.world.set_primitive(id, primitive);
        self.world.set_material(id, material);
        Some(id)
    }

    #[inline]
    pub fn despawn(&mut self, id: EntityId) -> bool {
        self.world.despawn(id)
    }

    #[inline]
    pub fn is_alive(&self, id: EntityId) -> bool {
        self.world.is_alive(id)
    }

    #[inline]
    pub fn clear_world(&mut self) {
        self.world.clear();
    }

    #[inline]
    pub fn entity_pos(&self, id: EntityId) -> Option<[f32; 3]> {
        self.world.position(id).map(|p| [p.x, p.y, p.z])
    }

    #[inline]
    pub fn set_entity_pos(&mut self, id: EntityId, pos: [f32; 3]) {
        self.world
            .set_position(id, Vec4::point(pos[0], pos[1], pos[2]));
    }

    #[inline]
    pub fn entity_rot(&self, id: EntityId) -> Option<[f32; 3]> {
        self.world.rotation(id).map(|r| [r.x, r.y, r.z])
    }

    #[inline]
    pub fn set_entity_rot(&mut self, id: EntityId, rot: [f32; 3]) {
        self.world.set_rotation(id, rot);
    }

    #[inline]
    pub fn set_entity_scale(&mut self, id: EntityId, scale: f32) {
        self.world.set_scale(id, scale);
    }

    #[inline]
    pub fn set_entity_scale_xyz(&mut self, id: EntityId, scale: [f32; 3]) {
        self.world.set_scale_xyz(id, scale);
    }

    #[inline]
    pub fn entity_scale_xyz(&self, id: EntityId) -> Option<[f32; 3]> {
        self.world.scale_xyz(id)
    }

    #[inline]
    pub fn set_entity_visible(&mut self, id: EntityId, visible: bool) {
        self.world.set_visible(id, visible);
    }

    #[inline]
    pub fn set_entity_tint(&mut self, id: EntityId, tint: Rgba32) {
        self.world.set_tint(id, tint);
    }

    #[inline]
    pub fn rotate_entity(&mut self, id: EntityId, rx: f32, ry: f32, rz: f32) {
        self.world.rotate_euler(id, rx, ry, rz);
    }

    #[inline]
    pub fn move_entity(&mut self, id: EntityId, dx: f32, dy: f32, dz: f32) {
        self.world.move_by(id, dx, dy, dz);
    }

    #[inline]
    pub fn entities_overlap(&self, a: EntityId, b: EntityId) -> bool {
        self.world.entities_overlap_spheres(a, b)
    }

    /// Draws a 2D line segment (queued on the active layer when layers are enabled).
    pub fn draw_line_2d(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: Rgba32) {
        if self.layers_enabled {
            let layer = self.layers.active_layer();
            self.layers.push(layer, LayerCmd::Line { x0, y0, x1, y1, color });
            return;
        }
        if !self.layers.is_visible(self.layers.active_layer()) {
            return;
        }
        self.ensure_overlay();
        self.ui.draw_line(&mut self.pkt, x0, y0, x1, y1, color);
    }

    /// Draws a hollow 2D rectangle outline without corner overdraw.
    pub fn draw_rect_outline_2d(&mut self, rect: Rect, thickness: f32, color: Rgba32) {
        if self.layers_enabled {
            let layer = self.layers.active_layer();
            self.layers.push(
                layer,
                LayerCmd::RectOutline {
                    x: rect.x,
                    y: rect.y,
                    w: rect.w,
                    h: rect.h,
                    thickness,
                    color,
                },
            );
            return;
        }
        if !self.layers.is_visible(self.layers.active_layer()) {
            return;
        }
        self.ensure_overlay();
        self.ui.draw_rect_outline(&mut self.pkt, rect, thickness, color);
    }

    /// Draws a vertically Gouraud-shaded 2D rectangle.
    pub fn draw_gradient_rect_2d(&mut self, rect: Rect, top: Rgba32, bottom: Rgba32) {
        if self.layers_enabled {
            let layer = self.layers.active_layer();
            self.layers.push(
                layer,
                LayerCmd::GradientRect {
                    x: rect.x,
                    y: rect.y,
                    w: rect.w,
                    h: rect.h,
                    top,
                    bottom,
                },
            );
            return;
        }
        if !self.layers.is_visible(self.layers.active_layer()) {
            return;
        }
        self.ensure_overlay();
        self.ui.draw_gradient_rect(&mut self.pkt, rect, top, bottom);
    }

    /// Sets continuous rumble on `port` and cancels any active `set_rumble_pulse` countdown.
    #[inline]
    pub fn set_rumble(&mut self, port: usize, small: bool, large: u8) {
        if port < self.rumble_timers.len() {
            self.rumble_timers[port] = 0.0;
        }
        match port {
            0 => self.pad0.set_rumble(small, large),
            1 => self.pad1.set_rumble(small, large),
            _ => {}
        }
    }

    /// Starts a new frame: polls DualShock 2 hardware pads, resets debug lines, begins Timer0 work counter, and clears GS targets.
    pub fn begin_frame(&mut self) {
        if self.fps.snapshot().frame_count == 0 {
            #[cfg(target_arch = "mips")]
            self.fps.reset(ps2_hal::timer::hw::read_timer0());
        }
        self.fps.begin_work();
        let dt = self.fps.snapshot().delta_secs;
        for (port, timer) in self.rumble_timers.iter_mut().enumerate() {
            if *timer > 0.0 {
                *timer = (*timer - dt).max(0.0);
                if *timer == 0.0 {
                    match port {
                        0 => self.pad0.set_rumble(false, 0),
                        1 => self.pad1.set_rumble(false, 0),
                        _ => {}
                    }
                }
            }
        }
        self.pad_driver.poll(0, &mut self.pad0);
        self.pad_driver.poll(1, &mut self.pad1);
        // Unwind any unclosed offscreen RenderTarget frames from the previous frame so UI,
        // camera aspect, layers, and main draw target are never left stuck offscreen.
        if self.rt_depth > 0 {
            let root = self.rt_stack[0];
            self.ui = root.saved_ui;
            self.layers_enabled = root.saved_layers_enabled;
            self.camera.aspect = root.saved_aspect;
            self.rt_stack = [crate::app::ActiveRtFrame::EMPTY; 4];
            self.rt_depth = 0;
        }
        self.debug_line_count = 0;
        self.render_stats = RenderStats::default();
        self.debug_3d.clear();
        self.overlay_started = false;
        self.sprite_cache.reset();
        self.pkt.clear();
        self.layers.clear();
        let (w, h) = self.resolution.dimensions();
        let dither = self.dither_enabled();
        emit_frame_begin(
            &mut self.pkt,
            &self.ui,
            FrameTargetDesc {
                draw_fbp: self.db.draw_fbp(),
                fbw: self.db.fbw(),
                fb_psm: self.db.psm(),
                zbp: self.zbp,
                zb_psm: self.depth.zb_psm(),
                width: w,
                height: h,
                clear_color: self.world.clear_color,
                dither,
            },
        );
    }

    pub(crate) fn flush_gif_if_needed(pkt: &mut GifPacket<2048>) {
        if pkt.remaining() >= 128 {
            return;
        }
        #[cfg(target_arch = "mips")]
        {
            ps2_dma::sender::hw::send_gif_async_ucab(pkt.finish_eop());
        }
        pkt.clear();
    }

    /// Restores Z-buffer writes (`ZMSK=0`) and reversed-Z `GEQUAL` depth test before issuing 3D geometry.
    pub(crate) fn prepare_3d_pass(&mut self) {
        Self::flush_gif_if_needed(&mut self.pkt);
        self.overlay_started = false;
        self.sprite_cache.reset();
        let _ = self.pkt.push_ad(
            GsReg::Zbuf1,
            encode_zbuf(self.zbp, self.depth.zb_psm(), false),
        );
        let depth_gequal = GsTestConfig {
            depth_test_enable: true,
            depth_test_method: 2, // GEQUAL (reversed-Z)
            ..GsTestConfig::default()
        };
        let _ = self.pkt.push_ad(GsReg::Test1, depth_gequal.encode());
    }

    pub fn draw_world(&mut self) {
        if self.layers_enabled {
            let mut active_layers = 0u8;
            self.world.for_each_renderable_layered(|_, _, _, _, l| {
                active_layers |= 1u8 << (l & 7);
            });
            for layer in Layer::ALL {
                if (active_layers & layer.bit()) != 0 {
                    self.layers.push(layer, LayerCmd::WorldLayer(layer as u8));
                }
            }
            if self.debug_3d.show_colliders || !self.debug_3d.is_empty() {
                self.layers.push(Layer::Effects, LayerCmd::Debug3d);
            }
            return;
        }
        let (w, h) = self.active_viewport();
        self.world.flush_dirty_transforms();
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
            None,
            &mut self.render_stats,
            |handle| textures.resolve_or_fallback(handle).tex0,
            Self::flush_gif_if_needed,
        );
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

    pub(crate) fn ensure_overlay_base(&mut self) {
        let was_len = self.pkt.len();
        Self::flush_gif_if_needed(&mut self.pkt);
        if self.pkt.len() < was_len {
            self.sprite_cache.reset();
        }
        if !self.overlay_started {
            let _ = self.pkt.push_ad(
                GsReg::Zbuf1,
                encode_zbuf(self.zbp, self.depth.zb_psm(), true),
            );
            self.ui.begin_overlay(&mut self.pkt);
            self.overlay_started = true;
        }
    }

    pub(crate) fn ensure_overlay(&mut self) {
        self.ensure_overlay_base();
        if self.sprite_cache.is_active() {
            let _ = self.pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
            self.sprite_cache.reset();
        }
    }

    /// Flushes remaining GIF commands, records CPU time, waits for VSync, and swaps GS framebuffers.
    pub fn end_frame(&mut self) {
        if self.layers_enabled {
            self.flush_layers();
        }
        if self.synth.is_ready() {
            self.synth.pump_stream();
        }
        #[cfg(target_arch = "mips")]
        {
            if !self.pkt.is_empty() {
                ps2_dma::sender::hw::send_gif_async_ucab(self.pkt.finish_eop());
            }
            ps2_dma::sender::hw::sync_all_graphics_dma();
            self.fps.end_work();
            ps2_hal::gs_priv::hw::wait_vsync();
            self.db.present_and_swap();
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = self.pkt.finish_eop();
            self.fps.end_work();
        }
        self.pkt.clear();
        self.fps.end_frame(self.resolution.target_hz());
    }
}
