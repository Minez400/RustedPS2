//! One-line debug telemetry toggle (`Debug::toggle_on(Btn::Select)`).

use ps2_hal::critical::CriticalCell;

use crate::api::Btn;
use crate::rt;

pub use ps2_engine::world_renderer::RenderStats;

struct DebugState {
    visible: bool,
    toggle_mask: u16,
}

static DEBUG_STATE: CriticalCell<DebugState> = CriticalCell::new(DebugState {
    visible: false,
    toggle_mask: 0,
});

pub(crate) fn reset_state() {
    DEBUG_STATE.with(|st| {
        st.visible = false;
        st.toggle_mask = 0;
    });
}

/// High-level hardware telemetry overlay helper (`FPS`, `CPU%`, `EE RAM`, `VRAM`).
pub struct Debug;

impl Debug {
    /// Automatically toggles the built-in top-left telemetry overlay whenever `btn` is pressed.
    #[inline]
    pub fn toggle_on(btn: Btn) {
        let mask = btn.mask().bits();
        DEBUG_STATE.with(|st| st.toggle_mask = mask);
    }

    #[inline]
    pub fn show(visible: bool) {
        DEBUG_STATE.with(|st| st.visible = visible);
    }

    #[inline]
    pub fn is_visible() -> bool {
        DEBUG_STATE.with(|st| st.visible)
    }

    /// Immediately displays the standalone RustedPS2 Panic Screen and halts the console safely.
    #[inline(always)]
    pub fn trigger_panic(origin: &str, detail: &str) -> ! {
        crate::panic_rt::trigger_panic(origin, detail)
    }

    /// Queues a 3D wireframe debug line rendered during the active frame's `draw_scene()`.
    #[inline]
    pub fn draw_line_3d(a: [f32; 3], b: [f32; 3], color: ps2_formats::Rgba32) {
        rt::with_app(|app| app.debug_3d.push_line(a, b, color));
    }

    /// Queues a 3D axis-aligned wireframe bounding box rendered during `draw_scene()`.
    #[inline]
    pub fn draw_box_3d(min: [f32; 3], max: [f32; 3], color: ps2_formats::Rgba32) {
        rt::with_app(|app| app.debug_3d.push_box(min, max, color));
    }

    /// Enables or disables automatic wireframe rendering of all active entity colliders (`Solid`=green, `Trigger`=yellow).
    #[inline]
    pub fn draw_colliders(enabled: bool) {
        rt::with_app(|app| app.debug_3d.show_colliders = enabled);
    }

    /// Returns the current frame's 3D draw-call, triangle, and frustum-culling counters.
    #[inline]
    pub fn render_stats() -> RenderStats {
        rt::with_app(|app| app.render_stats)
    }

    #[inline]
    pub(crate) fn toggle_mask_bits() -> u16 {
        DEBUG_STATE.with(|st| st.toggle_mask)
    }

    #[inline]
    pub(crate) fn flip() {
        DEBUG_STATE.with(|st| st.visible = !st.visible);
    }
}
