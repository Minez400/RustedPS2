//! Minimalist PS2 file explorer visual palette, badges, size formatting, and scrollbar helpers (`640x448`).

use ps2::prelude::*;

use crate::vfs_ops::{fmt_into, FileItem};

pub const BG_CLEAR: Rgba32 = rgb(10, 14, 22);
pub const BG_PANEL: Rgba32 = rgba(14, 20, 32, 0x76);
pub const BG_PANEL_DIM: Rgba32 = rgba(11, 16, 26, 0x6A);
pub const BG_ROW_ALT: Rgba32 = rgba(20, 28, 44, 0x3A);
pub const BG_ROW_SEL: Rgba32 = rgba(34, 82, 148, 0x72);
pub const BG_ROW_MARK: Rgba32 = rgba(22, 86, 68, 0x52);
pub const BORDER_DIM: Rgba32 = rgb(40, 56, 82);
pub const BORDER_ACCENT: Rgba32 = rgb(78, 160, 240);
pub const MODAL_BG: Rgba32 = rgba(10, 14, 24, 0x7C);

pub fn tag_color(item: &FileItem) -> Rgba32 {
    if item.is_parent {
        return ORANGE;
    }
    if (item.attr & 0x4000) != 0 {
        return YELLOW;
    }
    if item.is_dir {
        return CYAN;
    }
    match item.kind_tag() {
        "PRT" => YELLOW,
        "ELF" | "IRX" => GREEN,
        "SAV" => MAGENTA,
        "ISO" => ORANGE,
        "TXT" => YELLOW,
        "IMG" => rgb(132, 208, 255),
        _ => GRAY,
    }
}

pub fn format_size(bytes: u32, buf: &mut [u8; 24]) -> &str {
    if bytes < 1024 {
        fmt_into(buf, format_args!("{} B", bytes))
    } else if bytes < 1024 * 1024 {
        let kb10 = (bytes as u64 * 10) / 1024;
        fmt_into(buf, format_args!("{}.{} KB", kb10 / 10, kb10 % 10))
    } else {
        let mb10 = (bytes as u64 * 10) / (1024 * 1024);
        fmt_into(buf, format_args!("{}.{} MB", mb10 / 10, mb10 % 10))
    }
}

pub fn clip_text(s: &str, max: usize) -> &str {
    if s.len() <= max {
        s
    } else {
        let mut end = max;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        &s[..end]
    }
}

pub fn clip_text_tail(s: &str, max: usize) -> &str {
    if s.len() <= max {
        s
    } else {
        let mut start = s.len() - max;
        while start < s.len() && !s.is_char_boundary(start) {
            start += 1;
        }
        &s[start..]
    }
}

pub fn draw_scrollbar(
    x: f32,
    y: f32,
    track_h: f32,
    scroll: usize,
    total: usize,
    visible: usize,
    accent: Rgba32,
) {
    draw_rect(x, y, 4.0, track_h, rgba(22, 32, 50, 0x70));
    if total <= visible {
        return;
    }
    let ratio = (visible as f32) / (total as f32);
    let thumb_h = (track_h * ratio).max(16.0);
    let max_scroll = total.saturating_sub(visible).max(1);
    let clamped_scroll = scroll.min(max_scroll);
    let pos = ((clamped_scroll as f32) / (max_scroll as f32)) * (track_h - thumb_h);
    draw_rect(x, y + pos, 4.0, thumb_h, accent);
}
