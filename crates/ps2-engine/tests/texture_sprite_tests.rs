use ps2_cooker::texture::{
    cook_rgba_to_ps2tex_npot, TextureCookOptions, TextureTargetFormat,
};
use ps2_engine::anim::{SpriteAnim, SpriteSheet};
use ps2_engine::app::{AppConfig, Ps2App};
use ps2_engine::sprite::{emit_sprite_quad_cached, GsSpriteBatchCache, SpriteParams};
use ps2_engine::texture::{TextureError, TextureHandle, TextureInfo};
use ps2_formats::PixelStorageMode;
use ps2_hal::gif::GifPacket;
use ps2_engine::ui::UiContext;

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

#[test]
fn sprite_sheet_grid_and_anim_advance_frames_cleanly() {
    let tex = TextureHandle::from_raw_parts(0, 1);
    let sheet = SpriteSheet::grid(tex, 44, 47, 4, 1);
    assert_eq!(sheet.uv_rect(0), [0, 0, 44, 47]);
    assert_eq!(sheet.uv_rect(2), [88, 0, 132, 47]);

    let mut run = SpriteAnim::new(1, 2, 10.0, true);
    assert_eq!(run.current_frame(), 1);
    assert_eq!(run.step(0.11), 2);
    assert_eq!(run.step(0.11), 1);
    assert!(!run.is_finished());

    let mut oneshot = SpriteAnim::new(0, 3, 10.0, false);
    assert_eq!(oneshot.step(0.15), 1);
    assert_eq!(oneshot.step(0.20), 2);
    assert!(oneshot.is_finished());
    assert_eq!(oneshot.step(0.50), 2);
}

#[test]
fn sprite_batch_cache_skips_redundant_gs_state_for_consecutive_same_tex_sprites() {
    let tex = TextureInfo {
        padded_w: 64,
        padded_h: 64,
        content_w: 64,
        content_h: 64,
        tex0: 0xABCD_1234,
        psm: PixelStorageMode::Psmt4,
        tbp: 100,
        cbp: 200,
        blocks: 8,
        pinned: false,
    };
    let ui = UiContext::new(640.0, 448.0);
    let mut pkt = GifPacket::<64>::new();
    let mut cache = GsSpriteBatchCache::new();

    emit_sprite_quad_cached(&mut pkt, &ui, &tex, SpriteParams::at(10.0, 10.0), &mut cache, |_| {});
    let first_qws = pkt.len();
    emit_sprite_quad_cached(&mut pkt, &ui, &tex, SpriteParams::at(40.0, 10.0), &mut cache, |_| {});
    let second_qws = pkt.len() - first_qws;
    assert!(second_qws < first_qws, "cached 2nd sprite ({second_qws}) must emit fewer QWs than 1st ({first_qws})");

    cache.reset();
    let before_reset = pkt.len();
    emit_sprite_quad_cached(&mut pkt, &ui, &tex, SpriteParams::at(80.0, 10.0), &mut cache, |_| {});
    assert_eq!(pkt.len() - before_reset, first_qws);
}
