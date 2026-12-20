//! Real-time telemetry Debug Overlay (`FPS`, `ms`, `CPU%`, `EE RAM`, `VRAM`).

use ps2_formats::Rgba32;

use crate::custom_font::TextAlign;
use crate::fmt_stack::{format_stack, StackWriter};
use crate::telemetry::MemoryStats;
use crate::ui::{BuiltinTextStyle, Rect, UiContext};
use crate::world_renderer::RenderStats;
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_priv::Resolution;
use ps2_hal::timer::FpsSnapshot;

pub const MAX_DEBUG_LINES: usize = 6;

/// Snapshot metadata rendered inside [`draw_debug_overlay`].
pub struct OverlayFrameInfo<'a> {
    pub font_tex0: u64,
    pub resolution: Resolution,
    pub fps: FpsSnapshot,
    pub mem: MemoryStats,
    pub alive_entities: usize,
    pub render_stats: RenderStats,
    pub extra_lines: &'a [StackWriter<96>],
}

/// Draws the built-in system telemetry overlay and any custom user debug lines.
pub fn draw_debug_overlay<const N: usize>(
    pkt: &mut GifPacket<N>,
    ui: &UiContext,
    info: OverlayFrameInfo<'_>,
) {
    draw_debug_overlay_flushed(pkt, ui, info, |_| {});
}

pub fn draw_debug_overlay_flushed<const N: usize>(
    pkt: &mut GifPacket<N>,
    ui: &UiContext,
    info: OverlayFrameInfo<'_>,
    mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
) {
    let (screen_w, _) = info.resolution.dimensions();
    let box_w = ((screen_w as f32) - 24.0).clamp(240.0, 440.0);
    let box_h = 58.0 + (info.extra_lines.len() as f32) * 12.0;

    if pkt.remaining() < 40 {
        flush_if_needed(pkt);
    }
    ui.begin_overlay(pkt);
    ui.draw_panel(
        pkt,
        Rect::new(12.0, 12.0, box_w, box_h),
        Rgba32::new(8, 14, 28, 0x58),
        Rgba32::new(72, 188, 255, 0x80),
    );

    let line1 = format_stack::<96>(format_args!(
        "{} | {:.1} FPS ({:.1}ms) | CPU {:.0}%",
        info.resolution.label(),
        info.fps.fps,
        info.fps.frame_time_ms,
        info.fps.ee_cpu_percent
    ));
    let line2 = format_stack::<96>(format_args!(
        "EE Free: {} KB ({:.0}MB) | VRAM: {} KB | Ent: {}",
        info.mem.ee_free_kb(),
        info.mem.ee_total_mb(),
        info.mem.vram_free_kb(),
        info.alive_entities
    ));
    let line3 = format_stack::<96>(format_args!(
        "3D DC: {} | Tris: {} | Culled E:{} C:{}",
        info.render_stats.draw_calls,
        info.render_stats.triangles,
        info.render_stats.entities_culled,
        info.render_stats.chunks_culled
    ));

    ui.draw_text_batched(
        pkt,
        info.font_tex0,
        [20.0, 20.0],
        BuiltinTextStyle {
            scale: 1.0,
            align: TextAlign::Left,
            color: Rgba32::new(120, 230, 255, 0x80),
            shadow: false,
        },
        line1.as_str(),
        &mut flush_if_needed,
    );
    ui.draw_text_batched(
        pkt,
        info.font_tex0,
        [20.0, 33.0],
        BuiltinTextStyle {
            scale: 1.0,
            align: TextAlign::Left,
            color: Rgba32::new(225, 240, 255, 0x80),
            shadow: false,
        },
        line2.as_str(),
        &mut flush_if_needed,
    );
    ui.draw_text_batched(
        pkt,
        info.font_tex0,
        [20.0, 46.0],
        BuiltinTextStyle {
            scale: 1.0,
            align: TextAlign::Left,
            color: Rgba32::new(165, 215, 255, 0x80),
            shadow: false,
        },
        line3.as_str(),
        &mut flush_if_needed,
    );

    let mut i = 0;
    while i < info.extra_lines.len() {
        ui.draw_text_batched(
            pkt,
            info.font_tex0,
            [20.0, 59.0 + (i as f32) * 13.0],
            BuiltinTextStyle {
                scale: 1.0,
                align: TextAlign::Left,
                color: Rgba32::WHITE,
                shadow: false,
            },
            info.extra_lines[i].as_str(),
            &mut flush_if_needed,
        );
        i += 1;
    }
}
