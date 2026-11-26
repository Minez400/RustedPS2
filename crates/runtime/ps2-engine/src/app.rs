//! High-level PlayStation 2 engine runtime (`Ps2App`, `AppConfig`, `GameApp`).
//!
//! Eliminates raw `#![no_main]`, GS register setup, VRAM boilerplate, and timer math
//! while staying 100% `#![no_std]` and zero-heap in frame loops.

use core::fmt::Arguments;

use ps2_formats::{fnv1a_64, Align16, AssetKind, PixelStorageMode, Qword, Rgba32};
use ps2_gs::render::GsDoubleBuffer;
use ps2_gs::swizzle::log2_pow2;
use ps2_gs::tex_regs::{Tex0Config, TexFunction};
use ps2_gs::vram::{DisplayVramLayout, VramAllocator, VramError};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_priv::{FramebufferDepth, Resolution};
use ps2_hal::timer::{FpsCounter, FpsSnapshot};
use ps2_io::pad::PadState;
use ps2_io::spu2::Spu2Manager;
use ps2_vu::math::Vec4;

use crate::asset_loader::lookup_asset_by_hash;
use crate::camera::Camera;
use crate::custom_font::{
    FontCache, FontDrawDesc, FontError, FontHandle, FontReloadEntry, FontSlotTarget, TextAlign,
    TextStyle, MAX_FONT_SLOTS,
};
use crate::ecs::{EntityId, MeshComponent, World};
use crate::fmt_stack::{format_stack, StackWriter};
use crate::font::{bake_swizzled_font_atlas, FONT_ATLAS_H, FONT_ATLAS_W};
use crate::overlay::{draw_debug_overlay, OverlayFrameInfo, MAX_DEBUG_LINES};
use crate::scene::{SceneId, SceneManager};
use crate::sprite::{emit_nine_slice, emit_sprite_quad, NineSliceRect, SpriteParams};
use crate::telemetry::MemoryStats;
use crate::texture::{TextureCache, TextureError, TextureHandle, TextureInfo, TextureReloadEntry};
use crate::ui::UiContext;
use crate::world_renderer::{
    emit_frame_begin, generate_default_cube_tile, render_world_3d, FrameTargetDesc,
    WorldPassDesc, DEFAULT_CUBE_TEX_SIZE,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineError {
    Vram(VramError),
    WorldFull,
}

impl From<VramError> for EngineError {
    fn from(value: VramError) -> Self {
        Self::Vram(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolutionReport {
    pub resolution: Resolution,
    pub depth: FramebufferDepth,
    pub vram_free_bytes: u32,
    pub textures_reloaded: bool,
}

/// Startup configuration for [`Ps2App`].
#[derive(Clone, Copy, Debug)]
pub struct AppConfig {
    pub resolution: Resolution,
    pub depth: FramebufferDepth,
    pub flicker_filter: bool,
    pub clear_color: Rgba32,
    pub rpak_bytes: Option<&'static [u8]>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            resolution: Resolution::Ntsc640x448,
            depth: FramebufferDepth::Bit16,
            flicker_filter: true,
            clear_color: Rgba32::new(10, 16, 30, 0x80),
            rpak_bytes: None,
        }
    }
}

impl AppConfig {
    #[inline]
    pub const fn resolution(mut self, res: Resolution) -> Self {
        self.resolution = res;
        self
    }

    #[inline]
    pub const fn framebuffer_depth(mut self, depth: FramebufferDepth) -> Self {
        self.depth = depth;
        self
    }

    #[inline]
    pub const fn flicker_filter(mut self, enabled: bool) -> Self {
        self.flicker_filter = enabled;
        self
    }

    #[inline]
    pub const fn clear_color(mut self, color: Rgba32) -> Self {
        self.clear_color = color;
        self
    }

    #[inline]
    pub const fn mount_embedded_rpak(mut self, bytes: &'static [u8]) -> Self {
        self.rpak_bytes = Some(bytes);
        self
    }
}

/// Optional structured callback trait for Pyrite64-style multi-method apps.
pub trait GameApp: Sized {
    fn config() -> AppConfig {
        AppConfig::default()
    }
    fn init(ps2: &mut Ps2App) -> Self;
    fn update(&mut self, ps2: &mut Ps2App, dt: f32);
    fn draw(&mut self, ps2: &mut Ps2App);
}

#[repr(C, align(16))]
pub struct BuiltinStaging {
    pub font_swizzled: Align16<[u8; FONT_ATLAS_W * FONT_ATLAS_H]>,
    pub font_clut: Align16<[u32; 256]>,
    pub cube_swizzled: Align16<[u8; DEFAULT_CUBE_TEX_SIZE * DEFAULT_CUBE_TEX_SIZE]>,
    pub cube_clut: Align16<[u32; 256]>,
    pub dma_upload: Align16<[Qword; 64]>,
}

impl BuiltinStaging {
    pub const fn new() -> Self {
        Self {
            font_swizzled: Align16::new([0u8; FONT_ATLAS_W * FONT_ATLAS_H]),
            font_clut: Align16::new([0u32; 256]),
            cube_swizzled: Align16::new([0u8; DEFAULT_CUBE_TEX_SIZE * DEFAULT_CUBE_TEX_SIZE]),
            cube_clut: Align16::new([0u32; 256]),
            dma_upload: Align16::new([Qword::ZERO; 64]),
        }
    }
}

impl Default for BuiltinStaging {
    fn default() -> Self {
        Self::new()
    }
}

/// Core PlayStation 2 engine coordinator holding hardware buffers, scene, camera, and telemetry.
pub struct Ps2App {
    vram: VramAllocator,
    db: GsDoubleBuffer,
    resolution: Resolution,
    depth: FramebufferDepth,
    flicker_filter: bool,
    zbp: u16,
    fps: FpsCounter,
    spu2: Spu2Manager,
    pad0: PadState,
    pad1: PadState,
    pub world: World<64>,
    pub camera: Camera,
    pub ui: UiContext,
    pub scenes: SceneManager,
    pkt: GifPacket<2048>,
    staging: BuiltinStaging,
    font_tex0: u64,
    default_cube_tex0: u64,
    textures: TextureCache<32>,
    fonts: FontCache<MAX_FONT_SLOTS>,
    debug_lines: [StackWriter<96>; MAX_DEBUG_LINES],
    debug_line_count: usize,
    overlay_started: bool,
    dynamic_ee_used: usize,
    scratchpad_used: usize,
    pub rpak_bytes: Option<&'static [u8]>,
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
            debug_lines: [StackWriter::new(); 6],
            debug_line_count: 0,
            overlay_started: false,
            dynamic_ee_used: 0,
            scratchpad_used: 0,
            rpak_bytes: config.rpak_bytes,
        };
        app.upload_builtin_system_textures();
        app
    }

    fn upload_builtin_system_textures(&mut self) {
        let font_tex = self
            .vram
            .alloc_texture(FONT_ATLAS_W as u16, FONT_ATLAS_H as u16, PixelStorageMode::Psmt8)
            .expect("system font tex fits in VRAM");
        let cube_tex = self
            .vram
            .alloc_texture(
                DEFAULT_CUBE_TEX_SIZE as u16,
                DEFAULT_CUBE_TEX_SIZE as u16,
                PixelStorageMode::Psmt8,
            )
            .expect("default cube tex fits in VRAM");
        let font_clut = self
            .vram
            .alloc_clut(256, PixelStorageMode::Psmct32)
            .expect("system font clut fits");
        let cube_clut = self
            .vram
            .alloc_clut(256, PixelStorageMode::Psmct32)
            .expect("default cube clut fits");

        self.font_tex0 = Tex0Config {
            tbp0: font_tex.tbp,
            tbw: font_tex.tbw,
            psm: PixelStorageMode::Psmt8,
            tw: log2_pow2(FONT_ATLAS_W as u16).unwrap_or(7),
            th: log2_pow2(FONT_ATLAS_H as u16).unwrap_or(6),
            use_alpha: true,
            tfx: TexFunction::Modulate,
            cbp: font_clut.tbp,
            cpsm: PixelStorageMode::Psmct32,
            csm2: false,
            csa: 0,
            cld: 1,
        }
        .encode();

        self.default_cube_tex0 = Tex0Config {
            tbp0: cube_tex.tbp,
            tbw: cube_tex.tbw,
            psm: PixelStorageMode::Psmt8,
            tw: log2_pow2(DEFAULT_CUBE_TEX_SIZE as u16).unwrap_or(6),
            th: log2_pow2(DEFAULT_CUBE_TEX_SIZE as u16).unwrap_or(6),
            use_alpha: false,
            tfx: TexFunction::Modulate,
            cbp: cube_clut.tbp,
            cpsm: PixelStorageMode::Psmct32,
            csm2: false,
            csa: 0,
            cld: 1,
        }
        .encode();

        self.vram.pin_current_watermark();
        self.textures.set_fallback(
            self.default_cube_tex0,
            DEFAULT_CUBE_TEX_SIZE as u16,
            DEFAULT_CUBE_TEX_SIZE as u16,
        );

        bake_swizzled_font_atlas(
            self.staging.font_swizzled.get_mut(),
            self.staging.font_clut.get_mut(),
        );
        generate_default_cube_tile(&mut self.staging.cube_swizzled, &mut self.staging.cube_clut);

        #[cfg(target_arch = "mips")]
        {
            use ps2_dma::chain::DmaChainBuilder;
            use ps2_gs::tex_regs::{append_vram_upload_chain, VramUploadDesc};
            use ps2_hal::mmio::to_dma_phys_addr;

            let upload_buf = self.staging.dma_upload.get_mut();
            let mut chain = DmaChainBuilder::new(upload_buf);
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: font_tex.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: (FONT_ATLAS_W / 2) as u16,
                    height: (FONT_ATLAS_H / 2) as u16,
                    src_phys_addr: to_dma_phys_addr(self.staging.font_swizzled.get().as_ptr() as usize),
                    src_qwc: ((FONT_ATLAS_W * FONT_ATLAS_H) / 16) as u16,
                },
            );
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: font_clut.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: 16,
                    height: 16,
                    src_phys_addr: to_dma_phys_addr(self.staging.font_clut.get().as_ptr() as usize),
                    src_qwc: 64,
                },
            );
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: cube_tex.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: (DEFAULT_CUBE_TEX_SIZE / 2) as u16,
                    height: (DEFAULT_CUBE_TEX_SIZE / 2) as u16,
                    src_phys_addr: to_dma_phys_addr(self.staging.cube_swizzled.get().as_ptr() as usize),
                    src_qwc: ((DEFAULT_CUBE_TEX_SIZE * DEFAULT_CUBE_TEX_SIZE) / 16) as u16,
                },
            );
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: cube_clut.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: 16,
                    height: 16,
                    src_phys_addr: to_dma_phys_addr(self.staging.cube_clut.get().as_ptr() as usize),
                    src_qwc: 64,
                },
            );
            if let Ok(final_chain) = chain.finish_end() {
                ps2_dma::sender::hw::send_gif_chain(final_chain);
                ps2_dma::sender::hw::sync_all_graphics_dma();
            }
        }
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
        if port == 0 {
            &self.pad0
        } else {
            &self.pad1
        }
    }

    #[inline]
    pub fn set_pad_state(&mut self, port: usize, state: PadState) {
        if port == 0 {
            self.pad0 = state;
        } else {
            self.pad1 = state;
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

    /// Starts a new frame: resets active debug lines, begins Timer0 work counter, and clears GS targets.
    pub fn begin_frame(&mut self) {
        self.fps.begin_work();
        self.debug_line_count = 0;
        self.overlay_started = false;
        self.pkt.clear();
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

    fn flush_gif_if_needed(pkt: &mut GifPacket<2048>) {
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
            },
            Self::flush_gif_if_needed,
        );
    }

    fn ensure_overlay(&mut self) {
        Self::flush_gif_if_needed(&mut self.pkt);
        if !self.overlay_started {
            self.ui.begin_overlay(&mut self.pkt);
            self.overlay_started = true;
        }
    }

    fn reload_rpak_assets(
        &mut self,
        tex_snap: &[TextureReloadEntry],
        font_snap: &[FontReloadEntry],
    ) {
        let Some(rpak) = self.rpak_bytes else {
            return;
        };
        for entry in tex_snap {
            let owned_by_font = font_snap
                .iter()
                .any(|f| f.tex_slot_idx == entry.slot_idx);
            if owned_by_font {
                continue;
            }
            if let Ok((bytes, _)) =
                lookup_asset_by_hash(Some(rpak), entry.hash, Some(AssetKind::Texture))
            {
                let _ = self.textures.load_ps2tex_into_slot(
                    entry.slot_idx,
                    entry.hash,
                    bytes,
                    entry.pinned,
                    &mut self.vram,
                    &mut self.staging.cube_clut,
                );
            }
        }
        for fentry in font_snap {
            if let Ok((bytes, _)) =
                lookup_asset_by_hash(Some(rpak), fentry.hash, Some(AssetKind::Font))
            {
                let _ = self.fonts.load_ps2font_into_slots(
                    FontSlotTarget {
                        slot_idx: fentry.slot_idx,
                        tex_slot_override: Some(fentry.tex_slot_idx),
                        hash: fentry.hash,
                        pinned: fentry.pinned,
                    },
                    bytes,
                    &mut self.textures,
                    &mut self.vram,
                    &mut self.staging.cube_clut,
                );
            }
        }
    }

    /// Loads a pre-cooked `.ps2tex` image by virtual path (e.g. `"logo.png"`) from mounted `.rpak`.
    pub fn load_texture(&mut self, name: &str) -> Result<TextureHandle, TextureError> {
        let hash = fnv1a_64(name);
        if let Some(existing) = self.textures.find_by_hash(hash) {
            return Ok(existing);
        }
        let (bytes, _) = lookup_asset_by_hash(self.rpak_bytes, hash, Some(AssetKind::Texture))
            .map_err(|_| TextureError::NotFound)?;
        self.textures.load_ps2tex_by_hash(
            hash,
            bytes,
            false,
            &mut self.vram,
            &mut self.staging.cube_clut,
        )
    }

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

    pub fn load_texture_bytes(&mut self, name: &str, ps2tex_bytes: &[u8]) -> Result<TextureHandle, TextureError> {
        self.textures.load_ps2tex_bytes(
            name,
            ps2tex_bytes,
            false,
            &mut self.vram,
            &mut self.staging.cube_clut,
        )
    }

    pub fn load_texture_pinned(&mut self, name: &str, ps2tex_bytes: &[u8]) -> Result<TextureHandle, TextureError> {
        self.textures.load_ps2tex_bytes(
            name,
            ps2tex_bytes,
            true,
            &mut self.vram,
            &mut self.staging.cube_clut,
        )
    }

    #[inline]
    pub fn texture_info(&self, handle: TextureHandle) -> Option<&TextureInfo> {
        self.textures.get(handle)
    }

    pub fn draw_sprite(&mut self, handle: TextureHandle, x: f32, y: f32) {
        self.draw_sprite_ex(handle, SpriteParams::at(x, y));
    }

    pub fn draw_sprite_ex(&mut self, handle: TextureHandle, params: SpriteParams) {
        self.ensure_overlay();
        let info = self.textures.resolve_or_fallback(handle);
        emit_sprite_quad(&mut self.pkt, &self.ui, &info, params);
    }

    pub fn draw_nine_slice(
        &mut self,
        handle: TextureHandle,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        border: f32,
    ) {
        Self::flush_gif_if_needed(&mut self.pkt);
        self.overlay_started = true;
        let info = self.textures.resolve_or_fallback(handle);
        emit_nine_slice(
            &mut self.pkt,
            &self.ui,
            &info,
            NineSliceRect {
                x,
                y,
                w,
                h,
                border,
                tint: Rgba32::WHITE,
            },
        );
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
        self.ensure_overlay();
        self.fonts.emit_text(
            &mut self.pkt,
            &self.ui,
            &self.textures,
            self.font_tex0,
            FontDrawDesc {
                handle: font,
                x,
                y,
                scale,
                align: TextAlign::Left,
                color,
                text: msg,
            },
            Self::flush_gif_if_needed,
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
        self.ensure_overlay();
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
        self.ensure_overlay();
        self.ui
            .draw_text(&mut self.pkt, self.font_tex0, [x, y], 1.0, color, msg);
    }

    pub fn text_fmt(&mut self, x: f32, y: f32, color: Rgba32, args: Arguments<'_>) {
        let formatted = format_stack::<192>(args);
        self.text(x, y, color, formatted.as_str());
    }

    pub fn debug_line_fmt(&mut self, args: Arguments<'_>) {
        if self.debug_line_count < self.debug_lines.len() {
            self.debug_lines[self.debug_line_count] = format_stack::<96>(args);
            self.debug_line_count += 1;
        }
    }

    /// Renders a Pyrite64-style diagnostic HUD strip with FPS, frame time, resolution, EE RAM & VRAM free.
    pub fn debug_overlay(&mut self) {
        self.ensure_overlay();
        let snap = self.fps.snapshot();
        let mem = self.memory_stats();
        let alive = self.world.alive_count();
        draw_debug_overlay(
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
        );
    }

    /// Flushes remaining GIF commands, records CPU time, waits for VSync, and swaps GS framebuffers.
    pub fn end_frame(&mut self) {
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

    #[inline]
    pub fn dma_staging_buffers(&mut self) -> (&mut BuiltinStaging, &mut GifPacket<2048>) {
        (&mut self.staging, &mut self.pkt)
    }

    #[inline]
    pub fn vram_mut(&mut self) -> &mut VramAllocator {
        &mut self.vram
    }

    #[inline]
    pub fn spu2_mut(&mut self) -> &mut Spu2Manager {
        &mut self.spu2
    }

    #[inline]
    pub fn record_ee_dynamic_bytes(&mut self, bytes: usize) {
        self.dynamic_ee_used = bytes;
    }

    #[inline]
    pub fn record_scratchpad_bytes(&mut self, bytes: usize) {
        self.scratchpad_used = bytes;
    }
}

/// Runs a `GameApp` loop infinitely on PlayStation 2 EE hardware.
pub fn run_app<A: GameApp>() -> ! {
    let mut ps2 = Ps2App::init(A::config());
    let mut game = A::init(&mut ps2);
    loop {
        ps2.begin_frame();
        let dt = ps2.delta_secs();
        game.update(&mut ps2, dt);
        game.draw(&mut ps2);
        ps2.end_frame();
    }
}
