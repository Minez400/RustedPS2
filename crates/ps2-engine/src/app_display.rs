//! Display mode, resolution, bit-depth, flicker filter, and VRAM compaction on [`Ps2App`].

use ps2_hal::gs_priv::{FramebufferDepth, Resolution};
#[cfg(target_arch = "mips")]
use ps2_hal::timer::hw as timer_hw;
use ps2_io::pad::PadState;

use crate::app::Ps2App;
use crate::app_config::{EngineError, ResolutionReport};
use crate::custom_font::{FontReloadEntry, MAX_FONT_SLOTS};
use crate::telemetry::MemoryStats;
use crate::texture::TextureReloadEntry;
use crate::ui::UiContext;
use crate::world_renderer::{emit_frame_begin, FrameTargetDesc};
use ps2_gs::vram::DisplayVramLayout;
#[cfg(target_arch = "mips")]
use ps2_hal::gif::GifPacket;

impl Ps2App {
    #[inline]
    pub fn dither_enabled(&self) -> bool {
        self.dither_override
            .unwrap_or(matches!(self.depth, FramebufferDepth::Bit16))
    }

    pub fn set_rumble_pulse(&mut self, port: usize, small: bool, large: u8, duration_secs: f32) {
        if port >= 2 {
            return;
        }
        let dur = duration_secs.max(0.0);
        self.rumble_timers[port] = dur;
        match port {
            0 => self.pad0.set_rumble(small && dur > 0.0, if dur > 0.0 { large } else { 0 }),
            1 => self.pad1.set_rumble(small && dur > 0.0, if dur > 0.0 { large } else { 0 }),
            _ => {}
        }
    }

    #[inline]
    pub fn set_dither(&mut self, enabled: bool) {
        self.dither_override = Some(enabled);
    }

    #[inline]
    pub fn resolution(&self) -> Resolution {
        self.resolution
    }

    #[inline]
    pub fn depth(&self) -> FramebufferDepth {
        self.depth
    }

    #[inline]
    pub fn flicker_filter(&self) -> bool {
        self.flicker_filter
    }

    #[inline]
    pub fn fps(&self) -> ps2_hal::timer::FpsSnapshot {
        self.fps.snapshot()
    }

    #[inline]
    pub fn delta_secs(&self) -> f32 {
        self.fps.snapshot().delta_secs
    }

    #[inline]
    pub fn uptime_micros(&self) -> u64 {
        self.fps.total_micros()
    }

    #[inline]
    pub fn memory_stats(&self) -> MemoryStats {
        MemoryStats::collect(
            self.dynamic_ee_used,
            self.scratchpad_used,
            &self.vram,
            &self.spu2,
        )
    }

    #[inline]
    pub fn pad(&self, port: usize) -> &PadState {
        static DISCONNECTED_PAD: PadState = PadState::new();
        match port {
            0 => &self.pad0,
            1 => &self.pad1,
            _ => &DISCONNECTED_PAD,
        }
    }

    #[inline]
    pub fn set_pad_state(&mut self, port: usize, state: PadState) {
        match port {
            0 => self.pad0 = state,
            1 => self.pad1 = state,
            _ => {}
        }
    }

    pub fn set_resolution(&mut self, res: Resolution) -> Result<ResolutionReport, EngineError> {
        let depth = res.recommended_depth(self.depth);
        self.set_display_mode(res, depth, self.flicker_filter)
    }

    pub fn set_16bit_color(&mut self, enabled: bool) -> Result<ResolutionReport, EngineError> {
        let depth = if enabled {
            FramebufferDepth::Bit16
        } else {
            FramebufferDepth::Bit32
        };
        self.set_display_mode(self.resolution, depth, self.flicker_filter)
    }

    pub fn set_flicker_filter(&mut self, enabled: bool) -> Result<ResolutionReport, EngineError> {
        self.set_display_mode(self.resolution, self.depth, enabled)
    }

    pub fn compact_vram(&mut self) -> Result<ResolutionReport, EngineError> {
        self.set_display_mode_inner(self.resolution, self.depth, self.flicker_filter, true)
    }

    /// Reclaims all non-pinned scene VRAM blocks (textures & offscreen render targets) back to the
    /// pinned watermark without reconfiguring framebuffers or reloading pinned fonts/HUD textures.
    pub fn reset_scene_vram(&mut self) {
        self.vram.reset_textures();
        self.textures.clear_non_pinned();
        self.vram_epoch = self.vram_epoch.wrapping_add(1);
        self.rt_depth = 0;
        self.rt_stack = [crate::app::ActiveRtFrame::EMPTY; 4];
        self.sprite_cache.reset();
    }

    pub fn set_display_mode(
        &mut self,
        res: Resolution,
        depth: FramebufferDepth,
        flicker_filter: bool,
    ) -> Result<ResolutionReport, EngineError> {
        self.set_display_mode_inner(res, depth, flicker_filter, false)
    }

    fn set_display_mode_inner(
        &mut self,
        res: Resolution,
        depth: FramebufferDepth,
        flicker_filter: bool,
        compact_on_shrink: bool,
    ) -> Result<ResolutionReport, EngineError> {
        let mut tex_snap = [TextureReloadEntry {
            slot_idx: 0,
            generation: 1,
            hash: 0,
            pinned: false,
        }; 32];
        let tex_count = self.textures.snapshot_active(&mut tex_snap);
        let mut font_snap = [FontReloadEntry {
            slot_idx: 0,
            generation: 1,
            hash: 0,
            tex_slot_idx: 0,
            tex_generation: 1,
            pinned: false,
        }; MAX_FONT_SLOTS];
        let font_count = self.fonts.snapshot_active(&self.textures, &mut font_snap);

        let layout: DisplayVramLayout = if compact_on_shrink {
            self.db
                .reconfigure_layout_compacting(&mut self.vram, res, depth, flicker_filter)?
        } else {
            self.db
                .reconfigure_layout(&mut self.vram, res, depth, flicker_filter)?
        };
        self.zbp = layout.zb.fbp;
        self.resolution = res;
        self.depth = depth;
        self.flicker_filter = res.crtc_timing(flicker_filter).flicker_filter;

        let (w, h) = res.dimensions();
        self.ui = UiContext::new(w as f32, h as f32);
        self.camera.aspect = (w as f32) / (h.max(1) as f32);

        if layout.textures_invalidated {
            self.vram_epoch = self.vram_epoch.wrapping_add(1);
            self.rt_depth = 0;
            self.textures.clear_all();
            self.fonts.clear_all();
            self.upload_builtin_system_textures();
            self.reload_rpak_assets(&tex_snap[..tex_count], &font_snap[..font_count]);
        }

        #[cfg(target_arch = "mips")]
        {
            let mut mode_clear = GifPacket::<32>::new();
            emit_frame_begin(
                &mut mode_clear,
                &self.ui,
                FrameTargetDesc {
                    draw_fbp: self.db.display_fbp(),
                    fbw: self.db.fbw(),
                    fb_psm: self.db.psm(),
                    zbp: self.zbp,
                    zb_psm: self.depth.zb_psm(),
                    width: w,
                    height: h,
                    clear_color: self.world.clear_color,
                    dither: self.dither_enabled(),
                },
            );
            ps2_dma::sender::hw::send_gif_normal(mode_clear.finish_eop());
            ps2_dma::sender::hw::sync_all_graphics_dma();
            ps2_hal::gs_priv::hw::apply_video_mode(
                res,
                self.flicker_filter,
                self.db.display_fbp(),
                self.db.fbw(),
                self.db.psm(),
            );
        }

        self.pkt.clear();
        self.layers.clear();
        self.sprite_cache.reset();
        self.overlay_started = false;
        self.debug_line_count = 0;
        #[cfg(target_arch = "mips")]
        let now_ticks = timer_hw::read_timer0();
        #[cfg(not(target_arch = "mips"))]
        let now_ticks = 0u16;
        self.fps.reset(now_ticks);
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

        Ok(ResolutionReport {
            resolution: res,
            depth,
            vram_free_bytes: self.vram.usage().free_bytes,
            textures_reloaded: layout.textures_invalidated,
        })
    }
}
