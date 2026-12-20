//! Responsive HUD and interactive DualShock 2 `UiMenu` for `engine-demo`.

use ps2::prelude::*;

use crate::sandbox::Sandbox;

const SHADOW_OPTS: &[&str] = &["ALPHA", "DARKEN", "OFF"];
const RES_OPTS: &[&str] = &["480p", "480i", "240p"];

pub fn build_menu() -> UiMenu<8> {
    UiMenu::new([
        UiItem::toggle("GS Hardware Fog", true),
        UiItem::selector("Shadow Mode", 0, SHADOW_OPTS),
        UiItem::toggle("Collider Wireframes", false),
        UiItem::toggle("PIP Minimap (RT)", true),
        UiItem::selector("Resolution", 0, RES_OPTS),
        UiItem::toggle("Synth Ambient Drone", false),
        UiItem::toggle("Audio Muted", false),
        UiItem::action("Save Score (MC/host)"),
    ])
    .with_max_visible(8)
}

pub fn handle_menu_event(sb: &mut Sandbox, ev: UiEvent) {
    match ev {
        UiEvent::Moved(_) => Synth::play(SynthPreset::Click),
        UiEvent::Changed { index, value } => {
            Synth::play(SynthPreset::Confirm);
            match index {
                0 => sb.fog_on = value != 0,
                1 => sb.shadow_mode_idx = value.max(0) as usize,
                2 => sb.show_colliders = value != 0,
                3 => sb.pip_enabled = value != 0,
                4 => {
                    let target = match value {
                        0 => Res::Ntsc640x448Progressive,
                        1 => Res::Ntsc640x448,
                        _ => Res::Ntsc320x224,
                    };
                    if set_resolution(target) {
                        compact_vram();
                        sb.rebuild_pip_target();
                    }
                }
                5 => sb.drone_on = value != 0,
                6 => sb.muted = value != 0,
                _ => {}
            }
            sb.apply_visual_settings();
        }
        UiEvent::Activated(7) => sb.save_progress(),
        _ => {}
    }
}

pub fn draw_hud(sb: &Sandbox, menu: &UiMenu<8>, menu_open: bool) {
    let (sw_u, sh_u) = screen_size();
    let sw = sw_u as f32;
    let sh = sh_u as f32;

    // Floating 3D-projected label over the collectible beacon
    if let Some(bpos) = get_pos(sb.beacon) {
        if let Some([sx, sy]) = project_to_screen([bpos[0], bpos[1] + 0.75, bpos[2]]) {
            if sx > 24.0 && sx < sw - 24.0 && sy > 24.0 && sy < sh - 40.0 {
                text_outline!(sx, sy, YELLOW, BLACK, "BEACON");
            }
        }
    }

    // Live RenderTarget PIP minimap in top-right (hidden on tiny 240p screens to avoid crowding)
    if sb.pip_enabled && sw >= 480.0 {
        if let Some(rt) = sb.pip_rt {
            let px = sw - 142.0;
            let py = 12.0;
            draw_panel(px - 4.0, py - 4.0, 136.0, 104.0, rgba(6, 12, 26, 0x64), CYAN);
            rt.draw_at(px, py, 128.0, 96.0);
            text!(px + 4.0, py + 4.0, YELLOW, "PIP RT");
        }
    }

    // Top-left title & score
    text_shadow!(14.0, 14.0, CYAN, "RUSTEDPS2 ENGINE DEMO");
    text_right_scaled!(
        if sb.pip_enabled && sw >= 480.0 { sw - 156.0 } else { sw - 14.0 },
        14.0,
        1.0,
        YELLOW,
        "SCORE: {}  [{}]",
        sb.score,
        sb.save_status
    );

    if menu_open {
        let mw = (sw - 36.0).min(360.0);
        let mx = (sw - mw) * 0.5;
        let my = ((sh - 250.0) * 0.5).max(36.0);
        menu.draw(mx, my, mw);
    }

    // Responsive bottom bar (splits cleanly into 2 lines on 320x224)
    let compact = sw < 480.0;
    let bar_h = if compact { 36.0 } else { 26.0 };
    let bar_y = sh - bar_h;
    draw_gradient_rect(0.0, bar_y, sw, bar_h, rgba(6, 12, 26, 0x48), rgba(6, 12, 26, 0x78));

    let rs = Debug::render_stats();
    if compact {
        text!(
            8.0,
            bar_y + 5.0,
            CYAN,
            "{} | {:.0}FPS | Tris:{}",
            resolution_name(),
            fps(),
            rs.triangles
        );
        text!(8.0, bar_y + 19.0, GRAY, "[Start]Menu [X]Jump [Sel]Debug");
    } else {
        text!(
            12.0,
            bar_y + 8.0,
            CYAN,
            "{} | {:.1} FPS | DC:{} Tris:{} | VRAM:{}KB | [L-Stick]Move [X]Jump [Start]Menu [Sel]Debug",
            resolution_name(),
            fps(),
            rs.draw_calls,
            rs.triangles,
            free_vram_kb()
        );
    }
}
