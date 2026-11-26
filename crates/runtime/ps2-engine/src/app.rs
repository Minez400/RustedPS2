//! High-level PlayStation 2 engine coordinator (`Ps2App`, `run_app`).
//!
//! Eliminates raw `#![no_main]`, GS register setup, VRAM boilerplate, and timer math
//! while staying 100% `#![no_std]` and zero-heap in frame loops.

use ps2_formats::{fnv1a_64, Rgba32};
use ps2_gs::render::GsDoubleBuffer;
use ps2_gs::vram::{DisplayVramLayout, VramAllocator};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_priv::{FramebufferDepth, Resolution};
use ps2_hal::timer::{FpsCounter, FpsSnapshot};
use ps2_io::pad::PadState;
use ps2_io::pad_driver::PadDriver;
use ps2_io::spu2::Spu2Manager;
use ps2_vu::math::Vec4;

pub use crate::app_config::{
    run_app, AppConfig, BuiltinStaging, EngineError, GameApp, ResolutionReport,
};
use crate::audio::SoundBank;
use crate::camera::Camera;
use crate::custom_font::{FontCache, FontReloadEntry, MAX_FONT_SLOTS};
use crate::ecs::{EntityId, MeshComponent, World};
use crate::fmt_stack::StackWriter;
use crate::layers::{Layer, LayerCmd, LayerQueue};
use crate::mesh_loader::MeshCache;
use crate::overlay::MAX_DEBUG_LINES;
use crate::scene::{SceneId, SceneManager};
use crate::telemetry::MemoryStats;
use crate::texture::{TextureCache, TextureReloadEntry};
use crate::ui::UiContext;
use crate::world_renderer::{emit_frame_begin, render_world_3d, FrameTargetDesc, WorldPassDesc};

/// Core PlayStation 2 engine coordinator holding hardware buffers, scene, camera, and telemetry.
pub struct Ps2App {
    pub(crate) vram: VramAllocator,
    pub(crate) db: GsDoubleBuffer,
    pub(crate) resolution: Resolution,
    pub(crate) depth: FramebufferDepth,
    pub(crate) flicker_filter: bool,
    pub(crate) zbp: u16,
    pub(crate) fps: FpsCounter,
    pub(crate) spu2: Spu2Manager,
    pub(crate) pad0: PadState,
    pub(crate) pad1: PadState,
    pub(crate) pad_driver: PadDriver,
    pub world: World<64>,
    pub camera: Camera,
    pub ui: UiContext,
    pub scenes: SceneManager,
    pub(crate) pkt: GifPacket<2048>,
    pub(crate) staging: BuiltinStaging,
    pub(crate) font_tex0: u64,
    pub(crate) default_cube_tex0: u64,
    pub(crate) textures: TextureCache<32>,
    pub(crate) fonts: FontCache<MAX_FONT_SLOTS>,
    pub(crate) sounds: SoundBank<16>,
    pub(crate) meshes: MeshCache<16>,
    pub(crate) debug_lines: [StackWriter<96>; MAX_DEBUG_LINES],
    pub(crate) debug_line_count: usize,
    pub(crate) overlay_started: bool,
    pub(crate) dynamic_ee_used: usize,
    pub(crate) scratchpad_used: usize,
    pub rpak_bytes: Option<&'static [u8]>,
    pub(crate) layers: LayerQueue<96>,
    pub(crate) layers_enabled: bool,
}

impl Ps2App {
    /// Initializes GS, DMAC, Timers, VRAM, built-in 5x7 font & default textures, and world state.
    pub fn init(config: AppConfig) -> Self {
        let mut vram = VramAllocator::new();
        let (w, h) = config.resolution.dimensions();
        let layout = vram
            .reconfigure_display(w, h, config.depth)
            .expect("initial display layout fits in 4 MB VRAM");
        let timing = config.resolution.crtc_timing(config.flicker_filter);
        let db = if timing.flicker_filter {
            GsDoubleBuffer::new_filtered(
                layout.fb0.fbp,
                layout.fb1.fbp,
                layout.fb0.fbw,
                layout.fb0.psm,
            )
        } else {
            GsDoubleBuffer::new(
                layout.fb0.fbp,
                layout.fb1.fbp,
                layout.fb0.fbw,
                layout.fb0.psm,
            )
        };

        let mut world = World::<64>::new();
        world.clear_color = config.clear_color;
        let aspect = (w as f32) / (h.max(1) as f32);
        let camera = Camera::new(Vec4::point(0.0, 1.4, 5.8), Vec4::point(0.0, 0.0, 0.0), aspect);
        let ui = UiContext::new(w as f32, h as f32);

        #[cfg(target_arch = "mips")]
        {
            ps2_hal::gs_priv::hw::reset_gs_hardware();
            ps2_hal::dmac::hw::enable_dmac();
            ps2_hal::gs_priv::hw::apply_video_mode(
                config.resolution,
                timing.flicker_filter,
                db.display_fbp(),
                db.fbw(),
                db.psm(),
            );
        }

        let pad_driver = PadDriver::init();

        let mut app = Self {
            vram,
            db,
            resolution: config.resolution,
            depth: config.depth,
            flicker_filter: timing.flicker_filter,
            zbp: layout.zb.fbp,
            fps: FpsCounter::start_hardware(),
            spu2: Spu2Manager::new(),
            pad0: PadState::default(),
            pad1: PadState::default(),
            pad_driver,
            world,
            camera,
            ui,
            scenes: SceneManager::new(SceneId::from_name("main")),
            pkt: GifPacket::new(),
            staging: BuiltinStaging::new(),
            font_tex0: 0,
            default_cube_tex0: 0,
            textures: TextureCache::new(),
            fonts: FontCache::new(),
            sounds: SoundBank::new(),
            meshes: MeshCache::new(),
            debug_lines: [StackWriter::new(); 6],
            debug_line_count: 0,
            overlay_started: false,
            dynamic_ee_used: 0,
            scratchpad_used: 0,
            rpak_bytes: config.rpak_bytes,
            layers: LayerQueue::new(),
            layers_enabled: false,
        };
        app.upload_builtin_system_textures();
        app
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
    pub fn fps(&self) -> FpsSnapshot {
        self.fps.snapshot()
    }

    #[inline]
    pub fn delta_secs(&self) -> f32 {
        self.fps.snapshot().delta_secs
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

    /// Changes display resolution at runtime while preserving depth and flicker filter settings.
    pub fn set_resolution(&mut self, res: Resolution) -> Result<ResolutionReport, EngineError> {
        self.set_display_mode(res, self.depth, self.flicker_filter)
    }

    /// Enables/disables 16-bit (`PSMCT16S`/`PSMZ16S`) framebuffer + Z-buffer to reclaim ~1.68 MB VRAM.
    pub fn set_16bit_color(&mut self, enabled: bool) -> Result<ResolutionReport, EngineError> {
        let depth = if enabled {
            FramebufferDepth::Bit16
        } else {
            FramebufferDepth::Bit32
        };
        self.set_display_mode(self.resolution, depth, self.flicker_filter)
    }

    /// Reconfigures resolution, framebuffer bit depth, and CRTC flicker filter atomically.
    pub fn set_display_mode(
        &mut self,
        res: Resolution,
        depth: FramebufferDepth,
        flicker_filter: bool,
    ) -> Result<ResolutionReport, EngineError> {
        let mut tex_snap = [TextureReloadEntry {
            slot_idx: 0,
            hash: 0,
            pinned: false,
        }; 32];
        let tex_count = self.textures.snapshot_active(&mut tex_snap);
        let mut font_snap = [FontReloadEntry {
            slot_idx: 0,
            hash: 0,
            tex_slot_idx: 0,
            pinned: false,
        }; MAX_FONT_SLOTS];
        let font_count = self.fonts.snapshot_active(&self.textures, &mut font_snap);

        let layout: DisplayVramLayout =
            self.db
                .reconfigure_layout(&mut self.vram, res, depth, flicker_filter)?;
        self.zbp = layout.zb.fbp;
        self.resolution = res;
        self.depth = depth;
        self.flicker_filter = res.crtc_timing(flicker_filter).flicker_filter;

        let (w, h) = res.dimensions();
        self.ui = UiContext::new(w as f32, h as f32);
        self.camera.aspect = (w as f32) / (h.max(1) as f32);

        if layout.textures_invalidated {
            self.textures.clear_all();
            self.fonts.clear_all();
            self.upload_builtin_system_textures();
            self.reload_rpak_assets(&tex_snap[..tex_count], &font_snap[..font_count]);
        }

        #[cfg(target_arch = "mips")]
        ps2_hal::gs_priv::hw::apply_video_mode(
            res,
            self.flicker_filter,
            self.db.display_fbp(),
            self.db.fbw(),
            self.db.psm(),
        );

        // Discard any stale GIF commands or deferred overlay/layer state bound to the old mode
        // and seed the current frame target immediately if called mid-frame.
        self.pkt.clear();
        self.layers.clear();
        self.overlay_started = false;
        self.debug_line_count = 0;
        #[cfg(target_arch = "mips")]
        let now_ticks = ps2_hal::timer::hw::read_timer0();
        #[cfg(not(target_arch = "mips"))]
        let now_ticks = 0u16;
        self.fps.reset(now_ticks);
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
            },
        );

        Ok(ResolutionReport {
            resolution: res,
            depth,
            vram_free_bytes: self.vram.usage().free_bytes,
            textures_reloaded: layout.textures_invalidated,
        })
    }

    pub fn spawn_cube(&mut self, pos: [f32; 3], scale: f32, tint: Rgba32) -> Option<EntityId> {
        self.world
            .spawn(
                Vec4::point(pos[0], pos[1], pos[2]),
                [0.0, 0.0, 0.0],
                scale,
                1.75,
                Some(MeshComponent {
                    mesh_hash: fnv1a_64("builtin_cube"),
                    tex_hash: fnv1a_64("builtin_tile"),
                    tint,
                    visible: true,
                }),
            )
            .ok()
    }

    #[inline]
    pub fn rotate_entity(&mut self, id: EntityId, rx: f32, ry: f32, rz: f32) {
        self.world.rotate_euler(id, rx, ry, rz);
    }

    #[inline]
    pub fn move_entity(&mut self, id: EntityId, dx: f32, dy: f32, dz: f32) {
        self.world.move_by(id, dx, dy, dz);
    }

    /// Starts a new frame: polls DualShock 2 hardware pads, resets debug lines, begins Timer0 work counter, and clears GS targets.
    pub fn begin_frame(&mut self) {
        self.fps.begin_work();
        self.pad_driver.poll(0, &mut self.pad0);
        self.pad_driver.poll(1, &mut self.pad1);
        self.debug_line_count = 0;
        self.overlay_started = false;
        self.pkt.clear();
        self.layers.clear();
        let (w, h) = self.resolution.dimensions();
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
            },
        );
    }

    pub(crate) fn flush_gif_if_needed(pkt: &mut GifPacket<2048>) {
        if pkt.remaining() >= 128 {
            return;
        }
        #[cfg(target_arch = "mips")]
        {
            ps2_dma::sender::hw::send_gif_normal(pkt.finish_eop());
            ps2_dma::sender::hw::sync_all_graphics_dma();
        }
        pkt.clear();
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
            return;
        }
        let (w, h) = self.resolution.dimensions();
        self.overlay_started = false;
        render_world_3d(
            &mut self.pkt,
            &self.world,
            &self.camera,
            &self.ui,
            WorldPassDesc {
                screen_w: w as f32,
                screen_h: h as f32,
                default_tex0: self.default_cube_tex0,
                zb_psm: self.depth.zb_psm(),
                bilinear: true,
            },
            Self::flush_gif_if_needed,
        );
    }

    pub(crate) fn ensure_overlay(&mut self) {
        Self::flush_gif_if_needed(&mut self.pkt);
        if !self.overlay_started {
            self.ui.begin_overlay(&mut self.pkt);
            self.overlay_started = true;
        }
    }

    /// Flushes remaining GIF commands, records CPU time, waits for VSync, and swaps GS framebuffers.
    pub fn end_frame(&mut self) {
        if self.layers_enabled {
            self.flush_layers();
        }
        #[cfg(target_arch = "mips")]
        {
            if !self.pkt.is_empty() {
                ps2_dma::sender::hw::send_gif_normal(self.pkt.finish_eop());
                ps2_dma::sender::hw::sync_all_graphics_dma();
            }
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
