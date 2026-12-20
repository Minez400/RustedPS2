#![no_std]
#![no_main]

//! Flagship RustedPS2 Phase 1 + Phase 2 interactive 3D showcase.

mod hud;
mod sandbox;

use ps2::prelude::*;

#[ps2::main(resolution = "640x448p", audio = true, debug_toggle = "select")]
fn main() {
    let mut sb = sandbox::Sandbox::init();
    let mut menu = hud::build_menu();
    let mut menu_open = false;

    while next_frame() {
        let delta = dt().clamp(0.001, 0.05);
        if pad(0).just_pressed(Btn::Start) {
            menu_open = !menu_open;
            Synth::play(SynthPreset::Click);
        }

        if menu_open {
            let ev = menu.update_p0();
            if matches!(ev, UiEvent::Cancelled) {
                menu_open = false;
                Synth::play(SynthPreset::Click);
            } else {
                hud::handle_menu_event(&mut sb, ev);
            }
        }

        sb.step(delta, menu_open);
        sb.render_scene_and_pip();
        hud::draw_hud(&sb, &menu, menu_open);
    }
}
