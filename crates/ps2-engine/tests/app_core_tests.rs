use core::fmt::Write;

use ps2_engine::app::{AppConfig, Ps2App};
use ps2_engine::fmt_stack::StackWriter;
use ps2_engine::scene::{SceneId, SceneManager};
use ps2_formats::Rgba32;
use ps2_hal::gs_priv::{FramebufferDepth, Resolution};

#[test]
fn stack_writer_formats_utf8_and_truncates_on_char_boundaries() {
    let mut w = StackWriter::<10>::new();
    let _ = write!(w, "Olá çãé 123456");
    let s = w.as_str();
    assert!(s.len() <= 10);
    assert!(core::str::from_utf8(s.as_bytes()).is_ok());
    assert!(s.starts_with("Ol"));
}

#[test]
fn ps2_app_handles_resolution_depth_and_memory_stats_cleanly() {
    let mut app = Ps2App::init(
        AppConfig::default()
            .resolution(Resolution::Ntsc640x448)
            .framebuffer_depth(FramebufferDepth::Bit32),
    );
    let stats_32 = app.memory_stats();
    assert_eq!(stats_32.ee_total_bytes, 32 * 1024 * 1024);
    assert_eq!(stats_32.vram_total_bytes, 4 * 1024 * 1024);
    assert_eq!(stats_32.spu2_total_bytes, 2 * 1024 * 1024);
    assert_eq!(stats_32.scratchpad_total_bytes, 16 * 1024);
    assert!(stats_32.ee_free_kb() > 20 * 1024);
    assert!(stats_32.vram_free_kb() < 800);

    app.set_16bit_color(true).expect("16-bit depth fits");
    let stats_16 = app.memory_stats();
    assert!(stats_16.vram_free_bytes > stats_32.vram_free_bytes + 1_500_000);

    app.set_resolution(Resolution::Ntsc320x224)
        .expect("320x224 switch succeeds");
    assert_eq!(app.resolution(), Resolution::Ntsc320x224);
    assert!((app.ui.origin_x - (2048.0 - 160.0)).abs() < 0.01);
    assert!((app.ui.origin_y - (2048.0 - 112.0)).abs() < 0.01);
    assert!((app.camera.aspect - (320.0 / 224.0)).abs() < 0.01);

    // 720p uses square-pixel 640x360 (fits 32-bit); 1080i & SVGA 800x600 auto-select 16-bit depth.
    app.set_16bit_color(false).expect("restore 32-bit");
    let r720 = app
        .set_resolution(Resolution::Dtv720p)
        .expect("720p 640x360 succeeds");
    assert_eq!(r720.depth, FramebufferDepth::Bit32);
    assert_eq!(app.resolution().dimensions(), (640, 360));

    let r800 = app
        .set_resolution(Resolution::Vga800x600)
        .expect("SVGA 800x600 succeeds");
    assert_eq!(r800.depth, FramebufferDepth::Bit16);
    assert_eq!(app.resolution().dimensions(), (800, 600));

    let r1080 = app
        .set_resolution(Resolution::Dtv1080i)
        .expect("1080i 960x540 succeeds");
    assert_eq!(r1080.depth, FramebufferDepth::Bit16);
    assert_eq!(app.resolution().dimensions(), (960, 540));

    let cube = app
        .spawn_cube([1.0, 2.0, 3.0], 1.5, Rgba32::WHITE)
        .expect("cube spawns");
    app.rotate_entity(cube, 0.5, 1.0, 0.0);
    assert!(app.world.alive_count() >= 1);
}

#[test]
fn scene_manager_defers_switch_until_flush() {
    let mut mgr = SceneManager::new(SceneId::from_name("boot"));
    assert_eq!(mgr.current().hash(), SceneId::from_name("boot").hash());

    mgr.request_switch(SceneId::from_name("boss"));
    assert!(mgr.has_pending());
    assert_eq!(mgr.current().hash(), SceneId::from_name("boot").hash());

    let next = mgr.take_pending_transition();
    assert_eq!(next, Some(SceneId::from_name("boss")));
    assert_eq!(mgr.current().hash(), SceneId::from_name("boss").hash());
    assert!(!mgr.has_pending());
}
