//! Runtime coordinator & single-core EE cell backing `ps2::prelude::*` (`#![no_std]`, zero `LL`/`SC`).

use core::fmt::Arguments;

use ps2_engine::app::{AppConfig, Ps2App};
use ps2_engine::custom_font::{FontHandle, TextStyle};
use ps2_formats::Rgba32;
use ps2_hal::critical::{self, CriticalCell, CriticalPlacementCell};
use ps2_hal::gs_priv::{FramebufferDepth, Resolution};

#[derive(Clone, Copy)]
struct FrameMeta {
    frame_active: bool,
    headless_remaining: Option<u32>,
}

static ENGINE: CriticalPlacementCell<Ps2App> = CriticalPlacementCell::uninit();
static FRAME_META: CriticalCell<FrameMeta> = CriticalCell::new(FrameMeta {
    frame_active: false,
    headless_remaining: None,
});

#[inline(never)]
pub fn halt_forever() -> ! {
    critical::halt_forever()
}

#[inline]
pub fn with_app<R>(f: impl FnOnce(&mut Ps2App) -> R) -> R {
    ENGINE.with("ps2 runtime accessed outside #[ps2::main]", f)
}

/// Attempts to access `&mut Ps2App`, returning `None` if uninitialized OR currently borrowed
/// (never panics on re-entrancy, making it safe inside `Drop` guards and unwind paths).
#[inline]
pub fn try_with_app<R>(f: impl FnOnce(&mut Ps2App) -> R) -> Option<R> {
    ENGINE.try_with(f)
}

/// Returns accumulated runtime uptime in microseconds (`0` if called outside `#[ps2::main]` or while busy).
#[inline]
pub fn uptime_micros() -> u64 {
    try_with_app(|app| app.uptime_micros()).unwrap_or(0)
}

fn init_global(config: AppConfig, headless_frames: Option<u32>) {
    crate::debug::reset_state();
    FRAME_META.set(FrameMeta {
        frame_active: false,
        headless_remaining: headless_frames,
    });
    ENGINE.init_in_place(|slot| Ps2App::init_in_place_slot(slot, config));
}

fn clear_global() {
    crate::music::Music::stop();
    crate::debug::reset_state();
    FRAME_META.set(FrameMeta {
        frame_active: false,
        headless_remaining: None,
    });
    ENGINE.clear();
}

fn finish_active_frame() {
    let was_active = with_app(|app| {
        let active = FRAME_META.with(|m| {
            let prev = m.frame_active;
            m.frame_active = false;
            prev
        });
        if active {
            app.end_frame();
        }
        active
    });
    // Pump streaming music OUTSIDE `with_app` (interrupts enabled!) so SIFRPC / FILEIO DMA never stalls.
    if was_active {
        crate::music::step_music();
    }
}

struct HeadlessCleanup;

impl Drop for HeadlessCleanup {
    fn drop(&mut self) {
        clear_global();
    }
}

#[cfg(not(target_arch = "mips"))]
mod host_lock {
    use core::sync::atomic::{AtomicBool, Ordering};

    static HOST_TEST_LOCK: AtomicBool = AtomicBool::new(false);

    pub struct HostTestGuard;

    impl HostTestGuard {
        pub fn acquire() -> Self {
            while HOST_TEST_LOCK
                .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_err()
            {
                core::hint::spin_loop();
            }
            Self
        }
    }

    impl Drop for HostTestGuard {
        fn drop(&mut self) {
            HOST_TEST_LOCK.store(false, Ordering::Release);
        }
    }
}

/// Boot specification resolved at compile time by `#[ps2::main(...)]`
/// (video mode, framebuffer depth, flicker filter, clear color, debug button, and auto-embedded `.rpak`).
#[derive(Clone, Copy)]
pub struct ProjectBootConfig {
    pub resolution: Resolution,
    pub depth: FramebufferDepth,
    pub flicker_filter: bool,
    pub dither: Option<bool>,
    pub rpak: Option<&'static [u8]>,
    pub boot_logo: Option<bool>,
    pub audio_irx: Option<&'static [u8]>,
    pub clear_color: Option<Rgba32>,
    pub debug_toggle: Option<crate::api::Btn>,
}

impl Default for ProjectBootConfig {
    fn default() -> Self {
        let cfg = AppConfig::default();
        Self {
            resolution: cfg.resolution,
            depth: cfg.depth,
            flicker_filter: cfg.flicker_filter,
            dither: cfg.dither,
            rpak: cfg.rpak_bytes,
            boot_logo: cfg.boot_logo,
            audio_irx: cfg.audio_irx,
            clear_color: None,
            debug_toggle: None,
        }
    }
}

fn build_app_config_from_boot(boot: ProjectBootConfig) -> AppConfig {
    let mut cfg = AppConfig::default()
        .resolution(boot.resolution)
        .framebuffer_depth(boot.depth)
        .flicker_filter(boot.flicker_filter);
    if let Some(dither) = boot.dither {
        cfg = cfg.dither(dither);
    }
    if let Some(show) = boot.boot_logo {
        cfg = cfg.boot_logo(show);
    }
    if let Some(bytes) = boot.rpak {
        cfg = cfg.mount_embedded_rpak(bytes);
    }
    if let Some(audio) = boot.audio_irx {
        cfg = cfg.mount_audio_irx(audio);
    }
    if let Some(col) = boot.clear_color {
        cfg = cfg.clear_color(col);
    }
    cfg
}

/// Entry trampoline emitted by `#[ps2::main]` using compile-time hardware config + `.rpak`.
pub fn boot_and_run_with_config(boot: ProjectBootConfig, entry: fn()) -> ! {
    crate::panic_rt::install_crash_handlers();
    let cfg = build_app_config_from_boot(boot);
    init_global(cfg, None);
    if let Some(btn) = boot.debug_toggle {
        crate::debug::Debug::toggle_on(btn);
    }
    with_app(|app| app.run_boot_logo_splash(boot.boot_logo));
    entry();
    finish_active_frame();
    halt_forever()
}

/// Entry trampoline backwards-compatible with bare-metal RPAK-only startup.
pub fn boot_and_run(rpak: Option<&'static [u8]>, entry: fn()) -> ! {
    boot_and_run_with_config(
        ProjectBootConfig {
            rpak,
            ..ProjectBootConfig::default()
        },
        entry,
    )
}

/// Executes a `ps2::prelude` closure with compile-time boot config in host tests.
pub fn run_headless_with_boot(boot: ProjectBootConfig, max_frames: u32, entry: impl FnOnce()) {
    #[cfg(not(target_arch = "mips"))]
    let _host_lock = host_lock::HostTestGuard::acquire();
    let cfg = build_app_config_from_boot(boot);
    init_global(cfg, Some(max_frames));
    if let Some(btn) = boot.debug_toggle {
        crate::debug::Debug::toggle_on(btn);
    }
    let _cleanup = HeadlessCleanup;
    entry();
    finish_active_frame();
}

/// Executes a `ps2::prelude` closure for `max_frames` iterations in host unit tests.
pub fn run_headless_frames(config: AppConfig, max_frames: u32, entry: impl FnOnce()) {
    #[cfg(not(target_arch = "mips"))]
    let _host_lock = host_lock::HostTestGuard::acquire();
    init_global(config, Some(max_frames));
    let _cleanup = HeadlessCleanup;
    entry();
    finish_active_frame();
}

/// Advances the frame loop (`end_frame` if active -> pump `Music` -> check budget -> `begin_frame`).
pub fn advance_frame() -> bool {
    let keep_running = with_app(|app| {
        let was_active = FRAME_META.with(|m| {
            let prev = m.frame_active;
            m.frame_active = false;
            prev
        });
        if was_active {
            if crate::debug::Debug::is_visible() {
                app.debug_overlay();
            }
            app.end_frame();
        }
        let allow_next = FRAME_META.with(|m| {
            if let Some(rem) = m.headless_remaining.as_mut() {
                if *rem == 0 {
                    return false;
                }
                *rem -= 1;
            }
            true
        });
        if !allow_next {
            return false;
        }
        app.begin_frame();
        let mask = crate::debug::Debug::toggle_mask_bits();
        if mask != 0 && app.pad(0).just_pressed(ps2_io::pad::PadButtons::from_bits(mask)) {
            crate::debug::Debug::flip();
        }
        FRAME_META.with(|m| m.frame_active = true);
        true
    });
    if keep_running {
        crate::music::step_music();
    }
    keep_running
}

#[inline]
pub fn draw_text_fmt(x: f32, y: f32, color: Rgba32, args: Arguments<'_>) {
    with_app(|app| app.text_fmt(x, y, color, args));
}

#[inline]
pub fn draw_font_fmt(
    font: FontHandle,
    x: f32,
    y: f32,
    color: Rgba32,
    shadow: bool,
    args: Arguments<'_>,
) {
    draw_styled_fmt(
        font,
        x,
        y,
        TextStyle {
            color,
            shadow,
            ..TextStyle::default()
        },
        args,
    );
}

#[inline]
pub fn draw_styled_fmt(font: FontHandle, x: f32, y: f32, style: TextStyle, args: Arguments<'_>) {
    let formatted = ps2_engine::fmt_stack::format_stack::<192>(args);
    with_app(|app| app.draw_font_text_styled(font, x, y, style, formatted.as_str()));
}

#[inline]
pub fn draw_outline_fmt(
    x: f32,
    y: f32,
    scale: f32,
    color: Rgba32,
    outline_color: Rgba32,
    align: ps2_engine::custom_font::TextAlign,
    args: Arguments<'_>,
) {
    let formatted = ps2_engine::fmt_stack::format_stack::<192>(args);
    with_app(|app| {
        app.draw_text_outlined([x, y], scale, color, outline_color, align, formatted.as_str());
    });
}

#[inline]
pub fn debug_line_fmt(args: Arguments<'_>) {
    with_app(|app| app.debug_line_fmt(args));
}
