//! Runtime coordinator & single-core EE cell backing `ps2::prelude::*` (`#![no_std]`, zero `LL`/`SC`).

use core::cell::UnsafeCell;
use core::fmt::Arguments;

use ps2_engine::app::{AppConfig, Ps2App};
use ps2_engine::custom_font::{FontHandle, TextStyle};
use ps2_formats::Rgba32;
use ps2_hal::critical::{self, without_interrupts};

/// Trait implemented automatically by `#[ps2::script]`.
pub trait ScriptType {
    const SCRIPT_NAME: &'static str;
}

struct EngineState {
    app: Ps2App,
    frame_active: bool,
    headless_remaining: Option<u32>,
}

struct EngineCell {
    state: UnsafeCell<Option<EngineState>>,
    busy: UnsafeCell<bool>,
}

// Safety: PlayStation 2 EE `ps2_main` executes single-core with re-entrancy prevented by `busy` under `DI/EI`.
unsafe impl Sync for EngineCell {}

static ENGINE: EngineCell = EngineCell {
    state: UnsafeCell::new(None),
    busy: UnsafeCell::new(false),
};

#[inline(never)]
pub fn halt_forever() -> ! {
    critical::halt_forever()
}

fn acquire_slot() {
    let acquired = without_interrupts(|| unsafe {
        let b = ENGINE.busy.get();
        if *b {
            false
        } else {
            *b = true;
            true
        }
    });
    if !acquired {
        panic!("re-entrant ps2 runtime borrow detected");
    }
}

fn release_slot() {
    without_interrupts(|| unsafe {
        *ENGINE.busy.get() = false;
    });
}

struct SlotGuard;

impl Drop for SlotGuard {
    fn drop(&mut self) {
        release_slot();
    }
}

fn with_state<R>(f: impl FnOnce(&mut EngineState) -> R) -> R {
    acquire_slot();
    let _guard = SlotGuard;
    // Safety: Exclusive mutable access guaranteed by `acquire_slot()` and released on drop.
    let slot = unsafe { &mut *ENGINE.state.get() };
    let state = slot
        .as_mut()
        .expect("ps2 runtime accessed outside #[ps2::main]");
    f(state)
}

#[inline]
pub fn with_app<R>(f: impl FnOnce(&mut Ps2App) -> R) -> R {
    with_state(|st| f(&mut st.app))
}

fn init_global(config: AppConfig, headless_frames: Option<u32>) {
    acquire_slot();
    let _guard = SlotGuard;
    let app = Ps2App::init(config);
    // Safety: Exclusive access guaranteed by `acquire_slot()`.
    unsafe {
        *ENGINE.state.get() = Some(EngineState {
            app,
            frame_active: false,
            headless_remaining: headless_frames,
        });
    }
}

fn clear_global() {
    acquire_slot();
    let _guard = SlotGuard;
    // Safety: Exclusive access guaranteed by `acquire_slot()`.
    unsafe {
        *ENGINE.state.get() = None;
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

/// Entry trampoline emitted by `#[ps2::main]` on bare-metal PlayStation 2 hardware.
pub fn boot_and_run(rpak: Option<&'static [u8]>, entry: fn()) -> ! {
    let mut cfg = AppConfig::default();
    if let Some(bytes) = rpak {
        cfg = cfg.mount_embedded_rpak(bytes);
    }
    init_global(cfg, None);
    entry();
    with_state(|st| {
        if st.frame_active {
            st.app.end_frame();
            st.frame_active = false;
        }
    });
    halt_forever()
}

/// Executes a `ps2::prelude` closure for `max_frames` iterations in host unit tests.
pub fn run_headless_frames(config: AppConfig, max_frames: u32, entry: impl FnOnce()) {
    #[cfg(not(target_arch = "mips"))]
    let _host_lock = host_lock::HostTestGuard::acquire();
    init_global(config, Some(max_frames));
    let _cleanup = HeadlessCleanup;
    entry();
    with_state(|st| {
        if st.frame_active {
            st.app.end_frame();
            st.frame_active = false;
        }
    });
}

/// Advances the frame loop (`end_frame` if active -> check budget -> `begin_frame`).
pub fn advance_frame() -> bool {
    with_state(|st| {
        if st.frame_active {
            st.app.end_frame();
            st.frame_active = false;
        }
        if let Some(rem) = st.headless_remaining.as_mut() {
            if *rem == 0 {
                return false;
            }
            *rem -= 1;
        }
        st.app.begin_frame();
        st.frame_active = true;
        true
    })
}

#[inline]
pub fn draw_text_fmt(x: f32, y: f32, color: Rgba32, args: Arguments<'_>) {
    with_app(|app| app.text_fmt(x, y, color, args));
}

#[inline]
pub fn draw_font_fmt(font: FontHandle, x: f32, y: f32, color: Rgba32, shadow: bool, args: Arguments<'_>) {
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
pub fn debug_line_fmt(args: Arguments<'_>) {
    with_app(|app| app.debug_line_fmt(args));
}
