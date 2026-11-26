use ps2::prelude::*;

#[ps2::script]
pub struct TestSpinner {
    pub speed: f32,
}

#[ps2::main]
fn dummy_macro_entry_compiles() {
    let _ = free_ram_kb();
}

#[test]
fn facade_loop_telemetry_resolution_and_text_macro_work_on_host() {
    assert_eq!(<TestSpinner as ps2::__rt::ScriptType>::SCRIPT_NAME, "TestSpinner");

    let mut seen_frames = 0u32;
    let mut saw_res_change = false;
    let mut free_ram = 0usize;

    ps2::__rt::run_headless_frames(AppConfig::default(), 3, || {
        let cube = spawn_cube([0.0, 0.0, 0.0], 1.25);

        while next_frame() {
            seen_frames += 1;
            rotate(cube, 0.1, 0.2, 0.0);

            if seen_frames == 2 {
                set_resolution(Res::Ntsc320x224);
                saw_res_change = resolution_name() == "320x224 NI";
            }

            let _ = pad(0).down(Btn::Cross);
            free_ram = free_ram_kb();
            draw_scene();
            text!(24, 24, WHITE, "Frame {} FPS {:.1}", seen_frames, fps());
            text!(24, 40, "RAM {} KB VRAM {} KB", free_ram, free_vram_kb());
            show_debug();
        }
    });

    assert_eq!(seen_frames, 3);
    assert!(saw_res_change);
    assert!(free_ram > 20 * 1024);
}
