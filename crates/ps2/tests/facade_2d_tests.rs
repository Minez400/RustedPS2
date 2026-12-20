use ps2::draw::{Color, Draw};
use ps2::screen::{BlendMode, Screen, TexFilter};

#[test]
fn ps2_facade_exposes_phase2_screen_color_and_draw_apis() {
    assert_eq!(Color::from_hex_rgb(0x11_22_33), ps2::prelude::rgb(0x11, 0x22, 0x33));
    assert_eq!(BlendMode::Alpha, BlendMode::Alpha);
    assert_eq!(TexFilter::Linear, TexFilter::Linear);

    ps2::__rt::run_headless_frames(ps2::prelude::AppConfig::default(), 2, || {
        while ps2::prelude::next_frame() {
            Screen::clear(Color::from_hex_rgb(0x10_18_28));
            Screen::set_scissor(0, 0, 320, 224);
            Draw::rect(8.0, 8.0, 64.0, 32.0, Color::from_rgba8(255, 0, 128, 255));
            Draw::line(0.0, 0.0, 100.0, 100.0, Color::from_hex_rgb(0x00_FF_FF));
            Draw::circle(160.0, 112.0, 20.0, Color::from_hsv(120.0, 1.0, 1.0), true);
            Screen::reset_scissor();
        }
    });
}

#[test]
fn dx_helpers_rect_rng_easing_and_debug_toggle_work_cleanly() {
    use ps2::prelude::*;

    let a = Rect::new(10.0, 10.0, 20.0, 20.0);
    let b = Rect::new(25.0, 15.0, 10.0, 10.0);
    let c = Rect::new(40.0, 40.0, 5.0, 5.0);
    assert!(a.intersects(b));
    assert!(!a.intersects(c));
    assert_eq!(a.inset(2.0, 3.0), Rect::new(12.0, 13.0, 16.0, 14.0));

    let mut rng = Rng32::new(0);
    let r0 = rng.next_u32();
    let r1 = rng.next_u32();
    assert_ne!(r0, 0);
    assert_ne!(r0, r1);
    assert!((0.0..=1.0).contains(&rng.next_f32()));
    assert!((smoothstep(0.5) - 0.5).abs() < 1e-4);
    assert!((ease_out_quad(1.0) - 1.0).abs() < 1e-4);

    ps2::__rt::run_headless_frames(AppConfig::default(), 2, || {
        Debug::toggle_on(Btn::Select);
        Debug::show(true);
        assert!(Debug::is_visible());
        while next_frame() {
            ps2::frame(|app| {
                let _ = app.fps();
            });
        }
    });
}
