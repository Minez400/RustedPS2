use ps2_cooker::font::{pack_glyphs_to_ps2font, FontCookOptions, GlyphRasterInput};
use ps2_cooker::rpak::{pack_rpak, RpakInput};
use ps2_cooker::texture::{
    cook_rgba_to_ps2tex_npot, TextureCookOptions, TextureTargetFormat,
};
use ps2_engine::app::{AppConfig, Ps2App};
use ps2_formats::{AssetKind, PixelStorageMode};
use ps2_hal::gs_priv::{FramebufferDepth, Resolution};

#[test]
fn mounted_rpak_loads_assets_by_name_and_auto_reloads_across_resolution_growth() {
    let rgba = vec![255u8; 32 * 24 * 4];
    let tex_bytes = cook_rgba_to_ps2tex_npot(
        &rgba,
        32,
        24,
        TextureCookOptions::default(),
        TextureTargetFormat::Fixed(PixelStorageMode::Psmt8),
    )
    .unwrap()
    .to_bytes();

    let font_bytes = pack_glyphs_to_ps2font(
        &[GlyphRasterInput {
            ch: 'A',
            width: 8,
            height: 8,
            bearing_x: 0,
            bearing_y: 0,
            advance_x: 9,
            alpha: vec![255; 64],
        }],
        FontCookOptions::default(),
    )
    .unwrap()
    .bytes;

    let archive = pack_rpak(&[
        RpakInput {
            virtual_path: "logo.png".to_string(),
            kind: AssetKind::Texture,
            data: tex_bytes,
        },
        RpakInput {
            virtual_path: "ui.ttf".to_string(),
            kind: AssetKind::Font,
            data: font_bytes,
        },
    ])
    .unwrap();
    let static_rpak: &'static [u8] = Box::leak(archive.into_boxed_slice());

    let mut app = Ps2App::init(
        AppConfig::default()
            .resolution(Resolution::Ntsc320x224)
            .framebuffer_depth(FramebufferDepth::Bit16)
            .mount_embedded_rpak(static_rpak),
    );

    let tex = app.load_texture("logo.png").expect("load from rpak");
    let font = app.load_font("ui.ttf").expect("load font from rpak");
    assert_eq!(app.texture_info(tex).unwrap().content_w, 32);

    // Crescer para 640x448 Bit32 invalida o range antigo, mas auto-recarrega do .rpak sem perder o handle!
    let rep = app
        .set_display_mode(Resolution::Ntsc640x448, FramebufferDepth::Bit32, true)
        .expect("switch up");
    assert!(rep.textures_reloaded);
    assert!(app.texture_info(tex).is_some());
    assert!((app.measure_text(font, 1.0, "A").0 - 9.0).abs() < 0.01);
}
