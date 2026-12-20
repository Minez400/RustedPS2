use ps2_cooker::font::{pack_glyphs_to_ps2font, FontCookOptions, GlyphRasterInput};
use ps2_engine::app::{AppConfig, Ps2App};
use ps2_engine::custom_font::{TextAlign, TextStyle};
use ps2_formats::Rgba32;

#[test]
fn custom_font_measures_and_renders_ptbr_utf8_with_shadow_cleanly() {
    let mut app = Ps2App::init(AppConfig::default());
    let glyphs = vec![
        GlyphRasterInput {
            ch: ' ',
            width: 0,
            height: 0,
            bearing_x: 0,
            bearing_y: 0,
            advance_x: 6,
            alpha: vec![],
        },
        GlyphRasterInput {
            ch: 'O',
            width: 10,
            height: 14,
            bearing_x: 1,
            bearing_y: 0,
            advance_x: 12,
            alpha: vec![255; 140],
        },
        GlyphRasterInput {
            ch: 'l',
            width: 4,
            height: 14,
            bearing_x: 1,
            bearing_y: 0,
            advance_x: 6,
            alpha: vec![255; 56],
        },
        GlyphRasterInput {
            ch: 'á',
            width: 9,
            height: 14,
            bearing_x: 0,
            bearing_y: 0,
            advance_x: 10,
            alpha: vec![255; 126],
        },
    ];
    let bytes = pack_glyphs_to_ps2font(&glyphs, FontCookOptions::default())
        .expect("pack")
        .bytes;

    let font = app
        .load_font_bytes("ui/ptbr.ttf", &bytes)
        .expect("upload custom font");
    let (w, h) = app.measure_text(font, 1.0, "Olá\nOlá");
    assert!((w - 28.0).abs() < 0.01);
    assert!(h >= 30.0);

    app.begin_frame();
    app.draw_font_text(font, 24.0, 24.0, 1.0, Rgba32::WHITE, "Olá");
    app.draw_font_text_styled(
        font,
        160.0,
        60.0,
        TextStyle {
            align: TextAlign::Center,
            shadow: true,
            color: Rgba32::WHITE,
            scale: 1.0,
            ..TextStyle::default()
        },
        "Olá",
    );
    app.end_frame();

    let (bw, _) = app.measure_text(ps2_engine::custom_font::FontHandle::DEFAULT, 1.0, "Olá çã");
    assert!((bw - 36.0).abs() < 0.01, "expected 6 chars * 6px = 36, got {bw}");
}
