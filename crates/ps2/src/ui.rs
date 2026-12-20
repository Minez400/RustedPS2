//! Ergonomic DualShock 2 console UI widgets & DRY helpers
//! (`ps2::ui`: `UiMenu`, `UiItem`, `UiEvent`, `UiTheme`, `RepeatNav`, `draw_scrollbar`, `clip_utf8_*`).

use ps2_engine::custom_font::{FontHandle, TextAlign, TextStyle};
use ps2_engine::fmt_stack::format_stack;
use ps2_engine::ui::Rect;
use ps2_engine::ui_widgets::UiMenu as RawUiMenu;
pub use ps2_engine::ui_widgets::{UiEvent, UiItem, UiItemKind};
use ps2_formats::Rgba32;

use crate::api::{rgb, rgba, CYAN, GRAY, WHITE, YELLOW};
use crate::rt;

/// Color palette and row sizing for [`UiMenu::draw`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiTheme {
    pub panel_bg: Rgba32,
    pub panel_border: Rgba32,
    pub row_bg: Rgba32,
    pub row_selected_bg: Rgba32,
    pub row_border: Rgba32,
    pub row_selected_border: Rgba32,
    pub text_color: Rgba32,
    pub text_selected_color: Rgba32,
    pub accent_color: Rgba32,
    pub highlight_color: Rgba32,
    pub bar_bg: Rgba32,
    pub row_height: f32,
}

impl UiTheme {
    pub const DEFAULT: Self = Self {
        panel_bg: rgba(8, 14, 30, 0x6C),
        panel_border: rgba(88, 196, 255, 0x68),
        row_bg: rgba(10, 18, 40, 0x36),
        row_selected_bg: rgba(24, 52, 108, 0x72),
        row_border: rgba(40, 62, 110, 0x38),
        row_selected_border: CYAN,
        text_color: GRAY,
        text_selected_color: WHITE,
        accent_color: CYAN,
        highlight_color: YELLOW,
        bar_bg: rgb(16, 24, 48),
        row_height: 28.0,
    };
}

impl Default for UiTheme {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Reusable D-pad / analog stick auto-repeat navigator for lists, grids, and file managers.
#[derive(Clone, Copy, Debug)]
pub struct RepeatNav {
    initial_delay: f32,
    repeat_interval: f32,
    held_dir: (i8, i8),
    timer: f32,
    repeating: bool,
}

impl RepeatNav {
    /// Creates a navigator with console-standard `0.32s` initial hold delay and `0.09s` repeat step.
    #[inline]
    pub const fn new() -> Self {
        Self::with_timings(0.32, 0.09)
    }

    #[inline]
    pub const fn with_timings(initial_delay: f32, repeat_interval: f32) -> Self {
        Self {
            initial_delay,
            repeat_interval,
            held_dir: (0, 0),
            timer: 0.0,
            repeating: false,
        }
    }

    /// Resets held direction and repeat timers (e.g. when changing screens).
    #[inline]
    pub fn reset(&mut self) {
        self.held_dir = (0, 0);
        self.timer = 0.0;
        self.repeating = false;
    }

    /// Advances auto-repeat state from directional flags `(left, right, up, down)` and frame `dt`.
    /// Returns `(dx, dy)` in `{-1, 0, 1}` whenever an initial press or auto-repeat tick fires.
    pub fn update(&mut self, left: bool, right: bool, up: bool, down: bool, dt: f32) -> (i8, i8) {
        let dx = i8::from(right) - i8::from(left);
        let dy = i8::from(down) - i8::from(up);
        let dir = (dx, dy);
        if dir == (0, 0) {
            self.reset();
            return (0, 0);
        }
        if dir != self.held_dir {
            self.held_dir = dir;
            self.timer = 0.0;
            self.repeating = false;
            return dir;
        }
        let step_dt = if dt.is_finite() && dt > 0.0 {
            dt.min(0.25)
        } else {
            0.0
        };
        self.timer += step_dt;
        let threshold = if self.repeating {
            self.repeat_interval.max(0.01)
        } else {
            self.initial_delay.max(0.01)
        };
        if self.timer >= threshold {
            self.timer -= threshold;
            self.repeating = true;
            dir
        } else {
            (0, 0)
        }
    }
}

impl Default for RepeatNav {
    fn default() -> Self {
        Self::new()
    }
}

/// Returns the longest valid UTF-8 prefix of `s` containing at most `max_chars` Unicode scalars.
#[inline]
pub fn clip_utf8_prefix(s: &str, max_chars: usize) -> &str {
    if max_chars == 0 {
        return "";
    }
    match s.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => &s[..byte_idx],
        None => s,
    }
}

/// Returns the longest valid UTF-8 suffix of `s` containing at most `max_chars` Unicode scalars
/// (useful for truncating long file paths or URLs on the left).
#[inline]
pub fn clip_utf8_suffix(s: &str, max_chars: usize) -> &str {
    if max_chars == 0 {
        return "";
    }
    let total = s.chars().count();
    if total <= max_chars {
        return s;
    }
    let skip = total - max_chars;
    match s.char_indices().nth(skip) {
        Some((byte_idx, _)) => &s[byte_idx..],
        None => "",
    }
}

/// Draws a vertical scrollbar (track + proportional thumb) under a single runtime lock.
/// Does nothing when `total <= visible` or `visible == 0`.
#[allow(clippy::too_many_arguments)]
pub fn draw_scrollbar(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scroll: usize,
    visible: usize,
    total: usize,
    track_col: Rgba32,
    thumb_col: Rgba32,
) {
    if visible == 0 || total <= visible || w <= 0.0 || h <= 4.0 {
        return;
    }
    rt::with_app(|app| {
        draw_scrollbar_on(app, x, y, w, h, scroll, visible, total, track_col, thumb_col);
    });
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_scrollbar_on(
    app: &mut ps2_engine::app::Ps2App,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scroll: usize,
    visible: usize,
    total: usize,
    track_col: Rgba32,
    thumb_col: Rgba32,
) {
    if visible == 0 || total <= visible || w <= 0.0 || h <= 4.0 {
        return;
    }
    app.draw_rect_2d(x, y, w, h, track_col);
    let max_scroll = total - visible;
    let clamped_scroll = scroll.min(max_scroll);
    let thumb_h = ((visible as f32 / total as f32) * h).clamp(10.0, h);
    let travel = (h - thumb_h).max(0.0);
    let thumb_y = y + (clamped_scroll as f32 / max_scroll as f32) * travel;
    app.draw_rect_2d(x, thumb_y, w, thumb_h, thumb_col);
}

/// High-level DualShock 2 console menu with auto-repeat navigation, sliders, selectors, toggles,
/// optional custom `.ps2font` rendering, and single-lock batched drawing.
#[derive(Clone, Debug)]
pub struct UiMenu<const N: usize> {
    inner: RawUiMenu<N>,
    theme: UiTheme,
    font: FontHandle,
}

impl<const N: usize> UiMenu<N> {
    pub const fn new(items: [UiItem; N]) -> Self {
        Self {
            inner: RawUiMenu::new(items),
            theme: UiTheme::DEFAULT,
            font: FontHandle::DEFAULT,
        }
    }

    #[inline]
    pub const fn with_max_visible(mut self, max_visible: usize) -> Self {
        self.inner = self.inner.with_max_visible(max_visible);
        self
    }

    #[inline]
    pub const fn with_theme(mut self, theme: UiTheme) -> Self {
        self.theme = theme;
        self
    }

    /// Configures a custom cooked `.ps2font` (or [`FontHandle::DEFAULT`]) for all menu labels/values.
    #[inline]
    pub const fn with_font(mut self, font: FontHandle) -> Self {
        self.font = font;
        self
    }

    #[inline]
    pub fn set_font(&mut self, font: FontHandle) {
        self.font = font;
    }

    #[inline]
    pub fn set_theme(&mut self, theme: UiTheme) {
        self.theme = theme;
    }

    #[inline]
    pub const fn selected(&self) -> usize {
        self.inner.selected
    }

    #[inline]
    pub fn set_selected(&mut self, idx: usize) {
        self.inner.set_selected(idx);
    }

    #[inline]
    pub fn set_toggle(&mut self, idx: usize, val: bool) {
        self.inner.set_toggle(idx, val);
    }

    #[inline]
    pub fn set_slider(&mut self, idx: usize, val: i32) {
        self.inner.set_slider(idx, val);
    }

    #[inline]
    pub fn set_selector(&mut self, idx: usize, opt_idx: usize) {
        self.inner.set_selector(idx, opt_idx);
    }

    #[inline]
    pub fn item(&self, idx: usize) -> Option<&UiItem> {
        self.inner.item(idx)
    }

    #[inline]
    pub fn value_i32(&self, idx: usize) -> i32 {
        self.inner.item(idx).map_or(0, UiItem::value_i32)
    }

    /// Updates menu state from controller `port` (`0` or `1`) using frame delta `dt`.
    pub fn update(&mut self, port: usize, dt: f32) -> UiEvent {
        rt::with_app(|app| self.inner.update(app.pad(port), dt))
    }

    /// Shorthand updating from Player 1 (`port = 0`) using the engine's current frame `dt()`.
    pub fn update_p0(&mut self) -> UiEvent {
        rt::with_app(|app| {
            let dt = app.delta_secs();
            self.inner.update(app.pad(0), dt)
        })
    }

    /// Renders a clean translucent PlayStation 2 console menu panel at `(x, y)` with width `w`
    /// under **one single runtime lock** (zero per-row `DI`/`EI` churn).
    pub fn draw(&self, x: f32, y: f32, w: f32) {
        if N == 0 {
            return;
        }
        rt::with_app(|app| {
            let th = self.theme;
            let font = self.font;
            let vis = self.inner.max_visible.min(N).max(1);
            let (_, line_h) = app.measure_text(font, 1.0, "Ag");
            let text_h = if font == FontHandle::DEFAULT {
                8.0
            } else {
                line_h.max(10.0)
            };
            let row_h = th.row_height.max(text_h + 10.0);
            let h = (vis as f32) * row_h + 16.0;
            let has_scroll = N > vis;
            let right_pad = if has_scroll { 16.0 } else { 8.0 };
            let row_w = (w - 8.0 - right_pad).max(32.0);
            let right_text_x = x + 8.0 + row_w - 8.0;

            app.draw_panel_2d(x, y, w, h, th.panel_bg, th.panel_border);

            let start = self.inner.scroll_offset;
            let end = (start + vis).min(N);
            for (row, idx) in (start..end).enumerate() {
                let ry = y + 8.0 + (row as f32) * row_h;
                let sel = idx == self.inner.selected;
                let bg = if sel { th.row_selected_bg } else { th.row_bg };
                let border = if sel {
                    th.row_selected_border
                } else {
                    th.row_border
                };
                app.draw_panel_2d(x + 8.0, ry, row_w, row_h - 4.0, bg, border);

                let item = self.inner.items[idx];
                let label_col = if sel {
                    th.text_selected_color
                } else {
                    th.text_color
                };
                let prefix = if sel { ">" } else { " " };
                let ty = ry + ((row_h - 4.0) - text_h).max(0.0) * 0.5;
                let label_buf = format_stack::<128>(format_args!("{prefix} {}", item.label));
                app.draw_font_text_styled(
                    font,
                    x + 14.0,
                    ty,
                    TextStyle::new(label_col),
                    label_buf.as_str(),
                );

                match item.kind {
                    UiItemKind::Action => {}
                    UiItemKind::Toggle { value } => {
                        let col = if value {
                            th.accent_color
                        } else {
                            th.text_color
                        };
                        app.draw_font_text_styled(
                            font,
                            right_text_x,
                            ty,
                            TextStyle::new(col).align(TextAlign::Right),
                            if value { "ON" } else { "OFF" },
                        );
                    }
                    UiItemKind::Slider {
                        value, min, max, ..
                    } => {
                        let lo = i64::from(min.min(max));
                        let hi = i64::from(min.max(max));
                        let span = (hi - lo).max(1) as f32;
                        let ratio = (((i64::from(value) - lo) as f32) / span).clamp(0.0, 1.0);
                        let bar_w = (row_w * 0.28).clamp(32.0, 72.0);
                        let bar_x = (right_text_x - 40.0 - bar_w).max(x + 96.0);
                        app.draw_progress_bar_2d(
                            Rect::new(bar_x, ty + (text_h - 8.0).max(0.0) * 0.5, bar_w, 8.0),
                            ratio,
                            th.bar_bg,
                            if sel {
                                th.highlight_color
                            } else {
                                th.accent_color
                            },
                        );
                        let val_buf = format_stack::<32>(format_args!("{value}"));
                        app.draw_font_text_styled(
                            font,
                            right_text_x,
                            ty,
                            TextStyle::new(th.text_selected_color).align(TextAlign::Right),
                            val_buf.as_str(),
                        );
                    }
                    UiItemKind::Selector { index, options } => {
                        let opt = options.get(index).copied().unwrap_or("-");
                        let opt_buf = format_stack::<64>(format_args!("< {opt} >"));
                        let col = if sel {
                            th.highlight_color
                        } else {
                            th.accent_color
                        };
                        app.draw_font_text_styled(
                            font,
                            right_text_x,
                            ty,
                            TextStyle::new(col).align(TextAlign::Right),
                            opt_buf.as_str(),
                        );
                    }
                }
            }

            if has_scroll {
                draw_scrollbar_on(
                    app,
                    x + w - 10.0,
                    y + 8.0,
                    4.0,
                    h - 16.0,
                    start,
                    vis,
                    N,
                    th.bar_bg,
                    th.accent_color,
                );
            }
        });
    }
}
