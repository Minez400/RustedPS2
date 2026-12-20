//! Configuration types, error enum, and DMA staging storage for `Ps2App`.

use ps2_formats::{Align16, Qword, Rgba32};
use ps2_gs::vram::{VramAllocator, VramError};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_priv::{FramebufferDepth, Resolution};
use ps2_io::spu2::Spu2Manager;

use crate::app::Ps2App;
use crate::font::{FONT_ATLAS_H, FONT_ATLAS_W};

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
    pub dither: Option<bool>,
    pub clear_color: Rgba32,
    pub rpak_bytes: Option<&'static [u8]>,
    pub boot_logo: Option<bool>,
    pub audio_irx: Option<&'static [u8]>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            resolution: Resolution::Ntsc640x448,
            depth: FramebufferDepth::Bit16,
            flicker_filter: true,
            dither: None,
            clear_color: Rgba32::new(10, 16, 30, 0x80),
            rpak_bytes: None,
            boot_logo: None,
            audio_irx: None,
        }
    }
}

impl AppConfig {
    #[inline]
    pub const fn boot_logo(mut self, enabled: bool) -> Self {
        self.boot_logo = Some(enabled);
        self
    }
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
    pub const fn dither(mut self, enabled: bool) -> Self {
        self.dither = Some(enabled);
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

    #[inline]
    pub const fn mount_audio_irx(mut self, bytes: &'static [u8]) -> Self {
        self.audio_irx = Some(bytes);
        self
    }
}

/// Optional structured callback trait for multi-method `init`/`update`/`draw` apps.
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
    /// Shared 8 KB 16-byte-aligned pixel staging buffer (font atlas, cube tile, and unaligned
    /// texture DMA bounce — eliminates duplicate static `.bss` staging buffers).
    pub pixel_staging: Align16<[u8; FONT_ATLAS_W * FONT_ATLAS_H]>,
    /// Shared 1 KB 16-byte-aligned CLUT staging buffer (256 x RGBA32 entries).
    pub clut_staging: Align16<[u32; 256]>,
    pub dma_upload: Align16<[Qword; 64]>,
}

impl BuiltinStaging {
    pub const fn new() -> Self {
        Self {
            pixel_staging: Align16::new([0u8; FONT_ATLAS_W * FONT_ATLAS_H]),
            clut_staging: Align16::new([0u32; 256]),
            dma_upload: Align16::new([Qword::ZERO; 64]),
        }
    }

    /// Safe in-place zero-initialization into a `MaybeUninit<Self>` slot.
    pub fn init_in_place_slot(dst: &mut core::mem::MaybeUninit<Self>) -> &mut Self {
        // Safety: `BuiltinStaging` consists solely of zero-valid byte/integer/Qword arrays.
        unsafe {
            Self::init_in_place(dst.as_mut_ptr());
            dst.assume_init_mut()
        }
    }

    /// Zero-initializes `BuiltinStaging` directly in-place without a stack temporary.
    ///
    /// # Safety
    /// `dst` must be valid, 16-byte aligned, and writable for `size_of::<Self>()` bytes.
    pub unsafe fn init_in_place(dst: *mut Self) {
        unsafe { core::ptr::write_bytes(dst, 0, 1) };
    }
}

impl Default for BuiltinStaging {
    fn default() -> Self {
        Self::new()
    }
}

impl Ps2App {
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
/// Initializes `Ps2App` directly in static `.bss` to preserve the 256 KB EE stack.
pub fn run_app<A: GameApp>() -> ! {
    use ps2_hal::critical::{CriticalCell, CriticalPlacementCell};

    static APP_STORAGE: CriticalPlacementCell<Ps2App> = CriticalPlacementCell::uninit();
    static RUNNING: CriticalCell<bool> = CriticalCell::new(false);
    assert!(
        !RUNNING.replace(true),
        "ps2_engine::run_app may only be entered once"
    );

    let cfg = A::config();
    let boot_logo_opt = cfg.boot_logo;
    APP_STORAGE.init_in_place(|slot| Ps2App::init_in_place_slot(slot, cfg));
    APP_STORAGE.with("Ps2App initialized in run_app", |ps2| {
        ps2.run_boot_logo_splash(boot_logo_opt);
        let mut game = A::init(ps2);
        loop {
            ps2.begin_frame();
            let dt = ps2.delta_secs();
            game.update(ps2, dt);
            game.draw(ps2);
            ps2.end_frame();
        }
    })
}
