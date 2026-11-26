#![no_std]
//! Single-dependency ergonomic PlayStation 2 SDK facade (`use ps2::prelude::*;`).

pub mod api;
mod api_layers;
mod api_media;
pub mod prelude;
#[doc(hidden)]
pub mod rt;

pub use ps2_macros::{main, script};

#[doc(hidden)]
pub mod __rt {
    pub use crate::rt::{
        boot_and_run, debug_line_fmt, draw_font_fmt, draw_styled_fmt, draw_text_fmt,
        halt_forever, run_headless_frames, with_app, ScriptType,
    };
}

/// Low-level direct hardware & engine crates (`ps2_hal`, `ps2_dma`, `ps2_vu`, `ps2_gs`, `ps2_io`, `ps2_engine`).
pub mod raw {
    pub use ps2_dma as dma;
    pub use ps2_engine as engine;
    pub use ps2_formats as formats;
    pub use ps2_gs as gs;
    pub use ps2_hal as hal;
    pub use ps2_io as io;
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
}

/// Appends a custom formatted line to the Pyrite64-style `show_debug()` overlay.
#[macro_export]
macro_rules! debug_line {
    ($fmt:literal $(, $arg:expr)* $(,)?) => {
        $crate::__rt::debug_line_fmt(::core::format_args!($fmt $(, $arg)*))
    };
}
