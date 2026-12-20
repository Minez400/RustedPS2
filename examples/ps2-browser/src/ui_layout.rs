//! Shared screen geometry and pointer hit-testing for `ps2-browser` (single source of truth for UI + clicks).

use crate::browser::{BrowserState, MAX_TABS};
use crate::pages::SPEED_DIAL;

pub const TAB_BAR_H: f32 = 24.0;
pub const TOOLBAR_Y: f32 = 24.0;
pub const TOOLBAR_H: f32 = 34.0;
pub const CHROME_H: f32 = 60.0;
pub const FOOTER_H: f32 = 24.0;
pub const LINE_HEIGHT: f32 = 17.0;

#[derive(Clone, Copy, Debug)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    #[inline]
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px <= self.x + self.w && py <= self.y + self.h
    }

    #[inline]
    pub fn center(self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitTarget {
    None,
    Tab(usize),
    CloseTab(usize),
    NewTab,
    NetBadge,
    Back,
    Forward,
    Reload,
    Home,
    UrlBar,
    Bookmarks,
    ToggleTheme,
    MenuButton,
    SpeedDialSearch,
    SpeedDialTile(usize),
    SpeedDialNetGuide,
    SpeedDialHelp,
    DocLink(usize),
    FormInput(usize),
    FormSubmit(usize),
}

impl HitTarget {
    #[inline]
    pub const fn is_interactive(self) -> bool {
        !matches!(self, Self::None)
    }
}

pub fn viewport_rect(w: f32, h: f32) -> UiRect {
    UiRect::new(0.0, CHROME_H, w, (h - CHROME_H - FOOTER_H).max(160.0))
}

pub fn visible_doc_rows(screen_h: f32) -> usize {
    let vh = (screen_h - CHROME_H - FOOTER_H).max(160.0);
    (((vh - 28.0).max(LINE_HEIGHT)) / LINE_HEIGHT) as usize
}

pub fn tab_rect(idx: usize) -> UiRect {
    UiRect::new(6.0 + (idx as f32) * 108.0, 3.0, 104.0, 21.0)
}

pub fn close_tab_rect(idx: usize) -> UiRect {
    let tr = tab_rect(idx);
    UiRect::new(tr.x + tr.w - 17.0, tr.y + 3.0, 14.0, 15.0)
}

pub fn new_tab_rect(tab_count: usize) -> UiRect {
    UiRect::new(6.0 + (tab_count as f32) * 108.0, 4.0, 24.0, 18.0)
}

pub fn net_badge_rect(w: f32) -> UiRect {
    UiRect::new(w - 172.0, 3.0, 118.0, 18.0)
}

pub fn btn_back_rect() -> UiRect {
    UiRect::new(8.0, TOOLBAR_Y + 5.0, 24.0, 24.0)
}

pub fn btn_forward_rect() -> UiRect {
    UiRect::new(36.0, TOOLBAR_Y + 5.0, 24.0, 24.0)
}

pub fn btn_reload_rect() -> UiRect {
    UiRect::new(64.0, TOOLBAR_Y + 5.0, 24.0, 24.0)
}

pub fn btn_home_rect() -> UiRect {
    UiRect::new(92.0, TOOLBAR_Y + 5.0, 24.0, 24.0)
}

pub fn url_bar_rect(w: f32) -> UiRect {
    UiRect::new(124.0, TOOLBAR_Y + 5.0, (w - 252.0).max(120.0), 24.0)
}

pub fn btn_bookmarks_rect(w: f32) -> UiRect {
    UiRect::new(w - 120.0, TOOLBAR_Y + 5.0, 26.0, 24.0)
}

pub fn btn_theme_rect(w: f32) -> UiRect {
    UiRect::new(w - 90.0, TOOLBAR_Y + 5.0, 26.0, 24.0)
}

pub fn btn_menu_rect(w: f32) -> UiRect {
    UiRect::new(w - 60.0, TOOLBAR_Y + 5.0, 52.0, 24.0)
}

pub fn speed_dial_search_rect(w: f32) -> UiRect {
    let sw = (w - 120.0).min(460.0);
    UiRect::new((w - sw) * 0.5, CHROME_H + 50.0, sw, 28.0)
}

pub fn speed_dial_tile_rect(idx: usize, w: f32) -> UiRect {
    let cols = 3usize;
    let gap_x = 14.0;
    let gap_y = 14.0;
    let tile_w = ((w - 48.0 - gap_x * 2.0) / (cols as f32)).min(190.0);
    let total_w = tile_w * (cols as f32) + gap_x * 2.0;
    let start_x = (w - total_w) * 0.5;
    let start_y = CHROME_H + 98.0;
    let tile_h = 84.0;
    let col = idx % cols;
    let row = idx / cols;
    UiRect::new(
        start_x + (col as f32) * (tile_w + gap_x),
        start_y + (row as f32) * (tile_h + gap_y),
        tile_w,
        tile_h,
    )
}

pub fn speed_dial_net_guide_rect(w: f32) -> UiRect {
    UiRect::new(w * 0.5 - 196.0, CHROME_H + 292.0, 188.0, 26.0)
}

pub fn speed_dial_help_rect(w: f32) -> UiRect {
    UiRect::new(w * 0.5 + 8.0, CHROME_H + 292.0, 188.0, 26.0)
}

pub fn doc_line_rect(row: usize, w: f32) -> UiRect {
    UiRect::new(16.0, CHROME_H + 22.0 + (row as f32) * LINE_HEIGHT, w - 42.0, LINE_HEIGHT - 1.0)
}

/// Resolves which interactive element lies under the PS3 pointer `(cx, cy)`.
pub fn hit_test(st: &BrowserState, w: f32, h: f32, cx: f32, cy: f32) -> HitTarget {
    if cy < TAB_BAR_H {
        if net_badge_rect(w).contains(cx, cy) {
            return HitTarget::NetBadge;
        }
        for i in 0..st.tab_count {
            if st.tab_count > 1 && close_tab_rect(i).contains(cx, cy) {
                return HitTarget::CloseTab(i);
            }
            if tab_rect(i).contains(cx, cy) {
                return HitTarget::Tab(i);
            }
        }
        if st.tab_count < MAX_TABS && new_tab_rect(st.tab_count).contains(cx, cy) {
            return HitTarget::NewTab;
        }
        return HitTarget::None;
    }

    if cy < CHROME_H {
        if btn_back_rect().contains(cx, cy) {
            return HitTarget::Back;
        }
        if btn_forward_rect().contains(cx, cy) {
            return HitTarget::Forward;
        }
        if btn_reload_rect().contains(cx, cy) {
            return HitTarget::Reload;
        }
        if btn_home_rect().contains(cx, cy) {
            return HitTarget::Home;
        }
        if url_bar_rect(w).contains(cx, cy) {
            return HitTarget::UrlBar;
        }
        if btn_bookmarks_rect(w).contains(cx, cy) {
            return HitTarget::Bookmarks;
        }
        if btn_theme_rect(w).contains(cx, cy) {
            return HitTarget::ToggleTheme;
        }
        if btn_menu_rect(w).contains(cx, cy) {
            return HitTarget::MenuButton;
        }
        return HitTarget::None;
    }

    let vp = viewport_rect(w, h);
    if !vp.contains(cx, cy) {
        return HitTarget::None;
    }

    let tab = st.active();
    if tab.is_home_speed_dial() {
        if speed_dial_search_rect(w).contains(cx, cy) {
            return HitTarget::SpeedDialSearch;
        }
        for i in 0..SPEED_DIAL.len() {
            if speed_dial_tile_rect(i, w).contains(cx, cy) {
                return HitTarget::SpeedDialTile(i);
            }
        }
        if speed_dial_net_guide_rect(w).contains(cx, cy) {
            return HitTarget::SpeedDialNetGuide;
        }
        if speed_dial_help_rect(w).contains(cx, cy) {
            return HitTarget::SpeedDialHelp;
        }
        return HitTarget::None;
    }

    let vis = visible_doc_rows(h);
    let end = (tab.scroll + vis).min(tab.doc.line_count);
    for (row, idx) in (tab.scroll..end).enumerate() {
        let line = &tab.doc.lines[idx];
        if !doc_line_rect(row, w).contains(cx, cy) {
            continue;
        }
        if let Some(inp) = line.input_idx {
            let inp_i = inp as usize;
            if line.kind == ps2::raw::engine::html::BlockKind::SubmitButton {
                return HitTarget::FormSubmit(inp_i);
            }
            return HitTarget::FormInput(inp_i);
        }
        if let Some(lk) = line.link_idx {
            return HitTarget::DocLink(lk as usize);
        }
    }
    HitTarget::None
}
