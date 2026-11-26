use ps2_cooker::texture::{
    cook_rgba_to_ps2tex_npot, TextureCookOptions, TextureTargetFormat,
};
use ps2_engine::app::{AppConfig, Ps2App};
use ps2_engine::sprite::SpriteParams;
use ps2_engine::texture::TextureError;
use ps2_formats::PixelStorageMode;

#[test]
fn texture_cache_loads_deduplicates_handles_and_draws_npot_sprites() {
    let mut app = Ps2App::init(AppConfig::default());

    let w = 48u16;
    let h = 24u16;
    let rgba = vec![200u8; (w as usize) * (h as usize) * 4];
    let tex_bytes = cook_rgba_to_ps2tex_npot(
        &rgba,
        w,
        h,
        TextureCookOptions {
            target_psm: PixelStorageMode::Psmt8,
            swizzle: true,
        },
        TextureTargetFormat::Fixed(PixelStorageMode::Psmt8),
    )
    .expect("cook test tex")
    .to_bytes();

    // Padrao NPOT 48x24 -> 64x32
    let tex_a = app
        .load_texture_bytes("ui/btn.png", &tex_bytes)
        .expect("upload texture");
    let vram_after_first = app.memory_stats().vram_free_bytes;

    // Carregar o mesmo asset novamente reutiliza cache e nao gasta VRAM extra
    let tex_b = app
        .load_texture_bytes("ui/btn.png", &tex_bytes)
        .expect("cache hit");
    assert_eq!(tex_a, tex_b);
    assert_eq!(app.memory_stats().vram_free_bytes, vram_after_first);

    let info = app.texture_info(tex_a).expect("tex metadata");
    assert_eq!((info.content_w, info.content_h), (48, 24));
    assert_eq!((info.padded_w, info.padded_h), (64, 32));

    app.begin_frame();
    app.draw_sprite(tex_a, 16.0, 20.0);
    app.draw_sprite_ex(tex_a, SpriteParams::at(64.0, 20.0).scale(2.0).flip_x(true));
    app.draw_nine_slice(tex_a, 16.0, 64.0, 120.0, 48.0, 6.0);
    app.end_frame();

    assert_eq!(
        app.load_texture_bytes("bad", &[0u8; 4]),
        Err(TextureError::InvalidFormat)
    );
}
