//! High-level PlayStation 2 engine coordinator (`Ps2App`, `run_app`).
//!
//! Eliminates raw `#![no_main]`, GS register setup, VRAM boilerplate, and timer math
//! while staying 100% `#![no_std]` and zero-heap in frame loops.

#[cfg(target_arch = "mips")]
use ps2_formats::Rgba32;
use ps2_gs::render::GsDoubleBuffer;
use ps2_gs::vram::VramAllocator;
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_priv::{FramebufferDepth, Resolution};
use ps2_hal::timer::FpsCounter;
use ps2_io::pad::PadState;
use ps2_io::pad_driver::PadDriver;
use ps2_io::spu2::Spu2Manager;
use ps2_vu::math::Vec4;

pub use crate::app_config::{
    run_app, AppConfig, BuiltinStaging, EngineError, GameApp, ResolutionReport,
};
use crate::audio::SoundBank;
use crate::camera::Camera;
use crate::custom_font::{FontCache, MAX_FONT_SLOTS};
use crate::debug3d::Debug3dQueue;
use crate::ecs::World;
use crate::fmt_stack::StackWriter;
use crate::layers::LayerQueue;
use crate::mesh_loader::MeshCache;
use crate::overlay::MAX_DEBUG_LINES;
use crate::scene::{SceneId, SceneManager};
use crate::sprite::GsSpriteBatchCache;
use crate::synth::SynthEngine;
use crate::texture::TextureCache;
use crate::ui::UiContext;
use crate::world_renderer::RenderStats;
#[cfg(target_arch = "mips")]
use crate::world_renderer::{emit_frame_begin, FrameTargetDesc};

#[derive(Clone, Copy)]
pub(crate) struct ActiveRtFrame {
    pub(crate) target: Option<crate::render_target::RenderTarget>,
    pub(crate) saved_ui: UiContext,
    pub(crate) saved_layers_enabled: bool,
    pub(crate) saved_aspect: f32,
}

impl ActiveRtFrame {
    pub(crate) const EMPTY: Self = Self {
        target: None,
        saved_ui: UiContext::new(640.0, 448.0),
        saved_layers_enabled: false,
        saved_aspect: 640.0 / 448.0,
    };
}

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
    pub world: World<128>,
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
    pub(crate) layers: LayerQueue<128>,
    pub(crate) layers_enabled: bool,
    pub(crate) dither_override: Option<bool>,
    pub(crate) rumble_timers: [f32; 2],
    pub(crate) sprite_cache: GsSpriteBatchCache,
    pub(crate) lit_mpg_uploaded: bool,
    pub render_stats: RenderStats,
    pub debug_3d: Debug3dQueue<256>,
    pub synth: SynthEngine,
    pub(crate) vram_epoch: u32,
    pub(crate) rt_stack: [ActiveRtFrame; 4],
    pub(crate) rt_depth: usize,
}

impl Ps2App {
    /// Safe in-place initialization of `Ps2App` directly into a `MaybeUninit<Self>` slot without
    /// staging ~125 KB on the EE stack.
    pub fn init_in_place_slot(
        dst: &mut core::mem::MaybeUninit<Self>,
        config: AppConfig,
    ) -> &mut Self {
        // Safety: `init_into` writes every field of `Self` into `dst`.
        unsafe {
            Self::init_into(dst.as_mut_ptr(), config);
            dst.assume_init_mut()
        }
    }

    /// Initializes `Ps2App` directly into `dst` without creating a ~90 KB struct on the EE stack.
    ///
    /// # Safety
    /// `dst` must be valid, 16-byte aligned, and writable for `size_of::<Self>()` bytes.
    pub unsafe fn init_into(dst: *mut Self, config: AppConfig) {
        let mut vram = VramAllocator::new();
        let effective_depth = config.resolution.recommended_depth(config.depth);
        let (w, h) = config.resolution.dimensions();
        let layout = vram
            .reconfigure_display(w, h, effective_depth)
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

        let aspect = (w as f32) / (h.max(1) as f32);
        let camera = Camera::new(Vec4::point(0.0, 1.4, 5.8), Vec4::point(0.0, 0.0, 0.0), aspect);
        let ui = UiContext::new(w as f32, h as f32);

        #[cfg(target_arch = "mips")]
        {
            ps2_hal::gs_priv::hw::reset_gs_hardware();
            ps2_hal::dmac::hw::enable_dmac();
            let mut init_clear = GifPacket::<32>::new();
            emit_frame_begin(
                &mut init_clear,
                &ui,
                FrameTargetDesc {
                    draw_fbp: db.display_fbp(),
                    fbw: db.fbw(),
                    fb_psm: db.psm(),
                    zbp: layout.zb.fbp,
                    zb_psm: effective_depth.zb_psm(),
                    width: w,
                    height: h,
                    clear_color: config.clear_color,
                    dither: matches!(effective_depth, FramebufferDepth::Bit16),
                },
            );
            ps2_dma::sender::hw::send_gif_normal(init_clear.finish_eop());
            ps2_dma::sender::hw::sync_all_graphics_dma();
            ps2_hal::gs_priv::hw::apply_video_mode_initial(
                config.resolution,
                timing.flicker_filter,
                db.display_fbp(),
                db.fbw(),
                db.psm(),
                Rgba32::BLACK,
            );
        }

        let pad_driver = PadDriver::init();

        unsafe {
            core::ptr::addr_of_mut!((*dst).vram).write(vram);
            core::ptr::addr_of_mut!((*dst).db).write(db);
            core::ptr::addr_of_mut!((*dst).resolution).write(config.resolution);
            core::ptr::addr_of_mut!((*dst).depth).write(effective_depth);
            core::ptr::addr_of_mut!((*dst).flicker_filter).write(timing.flicker_filter);
            core::ptr::addr_of_mut!((*dst).zbp).write(layout.zb.fbp);
            core::ptr::addr_of_mut!((*dst).fps).write(FpsCounter::start_hardware());
            core::ptr::addr_of_mut!((*dst).spu2).write(Spu2Manager::new());
            core::ptr::addr_of_mut!((*dst).pad0).write(PadState::default());
            core::ptr::addr_of_mut!((*dst).pad1).write(PadState::default());
            core::ptr::addr_of_mut!((*dst).pad_driver).write(pad_driver);
            World::<128>::init_in_place(core::ptr::addr_of_mut!((*dst).world), config.clear_color);
            core::ptr::addr_of_mut!((*dst).camera).write(camera);
            core::ptr::addr_of_mut!((*dst).ui).write(ui);
            core::ptr::addr_of_mut!((*dst).scenes).write(SceneManager::new(SceneId::from_name("main")));
            GifPacket::<2048>::init_in_place(core::ptr::addr_of_mut!((*dst).pkt));
            BuiltinStaging::init_in_place(core::ptr::addr_of_mut!((*dst).staging));
            core::ptr::addr_of_mut!((*dst).font_tex0).write(0);
            core::ptr::addr_of_mut!((*dst).default_cube_tex0).write(0);
            TextureCache::<32>::init_in_place(core::ptr::addr_of_mut!((*dst).textures));
            FontCache::<4>::init_in_place(core::ptr::addr_of_mut!((*dst).fonts));
            core::ptr::addr_of_mut!((*dst).sounds).write(SoundBank::new());
            core::ptr::addr_of_mut!((*dst).meshes).write(MeshCache::new());
            let mut i = 0;
            while i < MAX_DEBUG_LINES {
                core::ptr::addr_of_mut!((*dst).debug_lines[i]).write(StackWriter::new());
                i += 1;
            }
            core::ptr::addr_of_mut!((*dst).debug_line_count).write(0);
            core::ptr::addr_of_mut!((*dst).overlay_started).write(false);
            core::ptr::addr_of_mut!((*dst).dynamic_ee_used).write(0);
            core::ptr::addr_of_mut!((*dst).scratchpad_used).write(0);
            core::ptr::addr_of_mut!((*dst).rpak_bytes).write(config.rpak_bytes);
            LayerQueue::<128>::init_in_place(core::ptr::addr_of_mut!((*dst).layers));
            core::ptr::addr_of_mut!((*dst).layers_enabled).write(false);
            core::ptr::addr_of_mut!((*dst).dither_override).write(config.dither);
            core::ptr::addr_of_mut!((*dst).rumble_timers).write([0.0; 2]);
            core::ptr::addr_of_mut!((*dst).sprite_cache).write(GsSpriteBatchCache::new());
            core::ptr::addr_of_mut!((*dst).lit_mpg_uploaded).write(false);
            core::ptr::addr_of_mut!((*dst).render_stats).write(RenderStats::default());
            Debug3dQueue::<256>::init_in_place(core::ptr::addr_of_mut!((*dst).debug_3d));
            let mut synth = SynthEngine::new();
            if config.audio_irx.is_some() {
                let _ = synth.init_hardware(config.audio_irx);
            }
            core::ptr::addr_of_mut!((*dst).synth).write(synth);
            core::ptr::addr_of_mut!((*dst).vram_epoch).write(0);
            core::ptr::addr_of_mut!((*dst).rt_stack).write([ActiveRtFrame::EMPTY; 4]);
            core::ptr::addr_of_mut!((*dst).rt_depth).write(0);
            (&mut *dst).upload_builtin_system_textures();
        }
    }

    /// Initializes GS, DMAC, Timers, VRAM, built-in 5x7 font & default textures, and world state.
    pub fn init(config: AppConfig) -> Self {
        let mut uninit = core::mem::MaybeUninit::<Self>::uninit();
        // Safety: `init_into` writes every field of `Self` before `assume_init()`.
        unsafe {
            Self::init_into(uninit.as_mut_ptr(), config);
            uninit.assume_init()
        }
    }

    #[inline]
    pub(crate) fn active_viewport(&self) -> (u16, u16) {
        if self.rt_depth > 0 {
            if let Some(rt) = self.rt_stack[self.rt_depth - 1].target {
                return (rt.width(), rt.height());
            }
        }
        self.resolution.dimensions()
    }
}
