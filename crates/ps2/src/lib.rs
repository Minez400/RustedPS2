#![no_std]
#![forbid(unsafe_code)]
//! Single-dependency ergonomic PlayStation 2 SDK facade (`use ps2::prelude::*;`).

pub mod api;
mod api_entity;
mod api_layers;
mod api_lights;
mod api_media;
mod api_pad;
mod api_world;
pub mod draw;
pub mod fs;
pub mod math;
mod panic_rt;
pub mod prelude;
pub mod render3d;
#[doc(hidden)]
pub mod rt;
pub mod screen;
pub mod sound;
pub mod system;

pub use ps2_hal::critical::{CriticalBorrowCell as StaticCell, OnceStatic as StaticSlot};
pub use ps2_macros::{
    embed_audio_irx, embed_core_irx, embed_hdd_irx, embed_native_net_irx, embed_net_irx,
    embed_usb_irx, main,
};

/// Executes a closure with direct single-lock access to [`ps2_engine::app::Ps2App`].
#[inline]
pub fn frame<R>(f: impl FnOnce(&mut ps2_engine::app::Ps2App) -> R) -> R {
    rt::with_app(f)
}

#[doc(hidden)]
pub mod __rt {
    pub use crate::api::Btn;
    pub use crate::panic_rt::{install_crash_handlers, panic_handler};
    pub use crate::rt::{
        boot_and_run, boot_and_run_with_config, debug_line_fmt, draw_font_fmt, draw_outline_fmt,
        draw_styled_fmt, draw_text_fmt, halt_forever, run_headless_frames,
        run_headless_with_boot, with_app, ProjectBootConfig,
    };
    pub use ps2_formats::Rgba32;
    pub use ps2_hal::gs_priv::{FramebufferDepth, Resolution};
}

pub mod archive;
pub mod config;
pub mod debug;
pub mod hw;
pub mod input;
pub mod mc;
mod mc_slot;
mod music;
pub mod net;
mod net_http;
mod net_transport;
pub mod pads;
pub mod particles;
pub mod physics;
pub mod ui;
pub mod video;

/// Low-level direct hardware & engine crates (`ps2_hal`, `ps2_dma`, `ps2_vu`, `ps2_gs`, `ps2_io`, `ps2_engine`).
pub mod raw {
    pub use ps2_dma as dma;
    pub use ps2_engine as engine;
    pub use ps2_formats as formats;
    pub use ps2_gs as gs;
    pub use ps2_hal as hal;
    pub use ps2_io as io;
    pub use ps2_tls as tls;
    pub use ps2_vu as vu;
}

/// Draws formatted HUD text onto the screen with zero heap allocation.
///
/// Forms:
/// - `text!(x, y, "FPS: {:.1}", fps());` (default built-in font + `WHITE`)
/// - `text!(x, y, CYAN, "RAM: {} KB", free_ram_kb());`
/// - `text!(font, x, y, WHITE, "Olá {}!", nome);` (custom `.ttf`/`.ps2font` with PT-BR UTF-8)
#[macro_export]
macro_rules! text {
    ($x:expr, $y:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_text_fmt(
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::WHITE,
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($x:expr, $y:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_text_fmt(
            ($x) as f32,
            ($y) as f32,
            $color,
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($font:expr, $x:expr, $y:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_font_fmt(
            $font,
            ($x) as f32,
            ($y) as f32,
            $color,
            false,
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
}

/// Draws formatted text with drop shadow using any loaded [`crate::prelude::FontHandle`].
#[macro_export]
macro_rules! text_shadow {
    ($x:expr, $y:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_font_fmt(
            $crate::prelude::FontHandle::DEFAULT,
            ($x) as f32,
            ($y) as f32,
            $color,
            true,
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($font:expr, $x:expr, $y:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_font_fmt(
            $font,
            ($x) as f32,
            ($y) as f32,
            $color,
            true,
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
}

/// Draws scaled text (optional custom font) with crisp nearest or AA atlas rendering.
#[macro_export]
macro_rules! text_scaled {
    ($x:expr, $y:expr, $scale:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $crate::prelude::FontHandle::DEFAULT,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                scale: ($scale) as f32,
                color: $color,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($font:expr, $x:expr, $y:expr, $scale:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $font,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                scale: ($scale) as f32,
                color: $color,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
}

/// Draws horizontally centered text around `x`.
#[macro_export]
macro_rules! text_center {
    ($x:expr, $y:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $crate::prelude::FontHandle::DEFAULT,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                align: $crate::prelude::TextAlign::Center,
                color: $color,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($x:expr, $y:expr, $scale:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $crate::prelude::FontHandle::DEFAULT,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                scale: ($scale) as f32,
                align: $crate::prelude::TextAlign::Center,
                color: $color,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($font:expr, $x:expr, $y:expr, $scale:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $font,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                scale: ($scale) as f32,
                align: $crate::prelude::TextAlign::Center,
                color: $color,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
}

/// Draws horizontally centered text with drop shadow around `x`.
#[macro_export]
macro_rules! text_center_shadow {
    ($x:expr, $y:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $crate::prelude::FontHandle::DEFAULT,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                align: $crate::prelude::TextAlign::Center,
                color: $color,
                shadow: true,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($x:expr, $y:expr, $scale:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $crate::prelude::FontHandle::DEFAULT,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                scale: ($scale) as f32,
                align: $crate::prelude::TextAlign::Center,
                color: $color,
                shadow: true,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($font:expr, $x:expr, $y:expr, $scale:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $font,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                scale: ($scale) as f32,
                align: $crate::prelude::TextAlign::Center,
                color: $color,
                shadow: true,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
}

/// Draws right-aligned text anchored at `x`.
#[macro_export]
macro_rules! text_right {
    ($x:expr, $y:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $crate::prelude::FontHandle::DEFAULT,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                align: $crate::prelude::TextAlign::Right,
                color: $color,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($x:expr, $y:expr, $scale:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $crate::prelude::FontHandle::DEFAULT,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                scale: ($scale) as f32,
                align: $crate::prelude::TextAlign::Right,
                color: $color,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($font:expr, $x:expr, $y:expr, $scale:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $font,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                scale: ($scale) as f32,
                align: $crate::prelude::TextAlign::Right,
                color: $color,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
}

/// Draws right-aligned text with drop shadow anchored at `x`.
#[macro_export]
macro_rules! text_right_shadow {
    ($x:expr, $y:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $crate::prelude::FontHandle::DEFAULT,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                align: $crate::prelude::TextAlign::Right,
                color: $color,
                shadow: true,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($x:expr, $y:expr, $scale:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $crate::prelude::FontHandle::DEFAULT,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                scale: ($scale) as f32,
                align: $crate::prelude::TextAlign::Right,
                color: $color,
                shadow: true,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($font:expr, $x:expr, $y:expr, $scale:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $font,
            ($x) as f32,
            ($y) as f32,
            $crate::prelude::TextStyle {
                scale: ($scale) as f32,
                align: $crate::prelude::TextAlign::Right,
                color: $color,
                shadow: true,
                ..$crate::prelude::TextStyle::default()
            },
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
}

/// Draws scaled right-aligned text anchored at `x`.
#[macro_export]
macro_rules! text_right_scaled {
    ($x:expr, $y:expr, $scale:expr, $color:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::text_right!($x, $y, $scale, $color, $fmt $(, $arg)*)
    };
}

/// Draws crisp outlined bitmap text centered horizontally around `x`.
#[macro_export]
macro_rules! text_outline {
    ($x:expr, $y:expr, $color:expr, $outline:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_outline_fmt(
            ($x) as f32,
            ($y) as f32,
            1.0f32,
            $color,
            $outline,
            $crate::prelude::TextAlign::Center,
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($x:expr, $y:expr, $scale:expr, $color:expr, $outline:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_outline_fmt(
            ($x) as f32,
            ($y) as f32,
            ($scale) as f32,
            $color,
            $outline,
            $crate::prelude::TextAlign::Center,
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($x:expr, $y:expr, $scale:expr, $color:expr, $outline:expr, $align:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_outline_fmt(
            ($x) as f32,
            ($y) as f32,
            ($scale) as f32,
            $color,
            $outline,
            $align,
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
}

/// Draws formatted text using a fluent [`crate::prelude::TextStyle`] (optional custom font).
///
/// Forms:
/// - `text_styled!(x, y, TextStyle::new(CYAN).scale(2.0).center().shadow(), "FASE {}", n);`
/// - `text_styled!(font, x, y, style, "Pontuação: {}", score);`
#[macro_export]
macro_rules! text_styled {
    ($x:expr, $y:expr, $style:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $crate::prelude::FontHandle::DEFAULT,
            ($x) as f32,
            ($y) as f32,
            $style,
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
    ($font:expr, $x:expr, $y:expr, $style:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::draw_styled_fmt(
            $font,
            ($x) as f32,
            ($y) as f32,
            $style,
            ::core::format_args!($fmt $(, $arg)*),
        )
    };
}

/// Appends a custom formatted line to the built-in `show_debug()` telemetry overlay.
#[macro_export]
macro_rules! debug_line {
    ($fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::debug_line_fmt(::core::format_args!($fmt $(, $arg)*))
    };
}
