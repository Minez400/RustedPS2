use ps2_engine::draw2d::{Color, Draw2d, TransformedSprite};
use ps2_engine::render_target::RenderTarget;
use ps2_engine::text_layout::{wrap_text_lines, TextEffect};
use ps2_engine::texture::TextureInfo;
use ps2_engine::tilemap::TileMap;
use ps2_engine::ui::UiContext;
use ps2_formats::{PixelStorageMode, Rgba32};
use ps2_gs::tex_regs::{BlendMode, TexFilter};
use ps2_gs::vram::VramAllocator;
use ps2_hal::gif::GifPacket;

#[test]
fn color_helpers_convert_hex_hsv_lerp_and_gs_alpha() {
    assert_eq!(Color::from_rgba8(255, 128, 64, 255), Rgba32::new(255, 128, 64, 0x80));
    assert_eq!(Color::from_rgba8(10, 20, 30, 0), Rgba32::new(10, 20, 30, 0));
    assert_eq!(Color::from_hex_rgb(0xFF_80_20), Rgba32::new(0xFF, 0x80, 0x20, 0x80));

    let red = Color::from_hsv(0.0, 1.0, 1.0);
    assert_eq!((red.r, red.g, red.b, red.a), (255, 0, 0, 0x80));

    let mid = Color::lerp(Rgba32::new(0, 100, 200, 0), Rgba32::new(100, 200, 0, 0x80), 0.5);
    assert_eq!(mid, Rgba32::new(50, 150, 100, 0x40));
}

#[test]
fn tint_srgb_and_tint_hex_map_to_gs_modulation_scale() {
    assert_eq!(Color::NEUTRAL_TINT, Rgba32::new(128, 128, 128, 0x80));
    assert_eq!(Color::tint_hex(0xFFFFFF), Rgba32::new(128, 128, 128, 0x80));
    assert_eq!(Color::tint_rgba8(83, 83, 83, 255), Rgba32::new(42, 42, 42, 0x80));
    assert_eq!(Color::tint_rgba8(0, 0, 0, 0), Rgba32::new(0, 0, 0, 0));
}

#[test]
fn draw2d_emits_triangle_quad_circle_rotated_sprite_and_scissor() {
    let mut pkt = GifPacket::<256>::new();
    let ui = UiContext::new(640.0, 448.0);

    Draw2d::emit_scissor(&mut pkt, &ui, 16, 24, 320, 200);
    Draw2d::emit_triangle(
        &mut pkt,
        &ui,
        [10.0, 10.0],
        [50.0, 10.0],
        [30.0, 40.0],
        [Rgba32::WHITE; 3],
        BlendMode::Alpha,
    );
    Draw2d::emit_quad(
        &mut pkt,
        &ui,
        [
            [60.0, 20.0],
            [120.0, 20.0],
            [130.0, 80.0],
            [50.0, 80.0],
        ],
        [Rgba32::WHITE; 4],
        BlendMode::Additive,
    );
    Draw2d::emit_circle(&mut pkt, &ui, 200.0, 150.0, 24.0, 12, Rgba32::WHITE, true, BlendMode::Alpha);

    let tex = TextureInfo {
        padded_w: 64,
        padded_h: 64,
        content_w: 48,
        content_h: 48,
        tex0: 0x1234,
        psm: PixelStorageMode::Psmt8,
        tbp: 100,
        cbp: 200,
        blocks: 16,
        pinned: false,
    };
    Draw2d::emit_transformed_sprite(
        &mut pkt,
        &ui,
        &tex,
        TransformedSprite {
            x: 320.0,
            y: 224.0,
            w: 48.0,
            h: 48.0,
            pivot_x: 24.0,
            pivot_y: 24.0,
            angle_rad: 0.75,
            uv_rect: [0, 0, 48, 48],
            tint: Rgba32::WHITE,
            filter: TexFilter::Linear,
            blend: BlendMode::Alpha,
            flip_x: false,
            flip_y: false,
        },
        |_| {},
    );
    Draw2d::emit_reset_scissor(&mut pkt, &ui, 640, 448);
    assert!(pkt.len() > 24);
}

#[test]
fn render_target_binds_offscreen_frame_and_exposes_sampling_tex0() {
    let mut vram = VramAllocator::new();
    let rt = RenderTarget::alloc(&mut vram, 128, 128, PixelStorageMode::Psmct32)
        .expect("alloc 128x128 render target");
    assert_eq!(rt.width(), 128);
    assert_eq!(rt.height(), 128);
    assert_ne!(rt.as_tex0(), 0);

    let mut pkt = GifPacket::<64>::new();
    rt.emit_bind(&mut pkt);
    rt.emit_unbind(&mut pkt, 0, 10, PixelStorageMode::Psmct32, 640, 448);
    assert!(pkt.len() >= 6);
}

#[test]
fn text_layout_wraps_lines_by_pixel_width_and_computes_outline_offsets() {
    let text = "Olá PS2 Rusted Engine Testando Quebra";
    let lines = wrap_text_lines::<8>(text, 100.0, |slice| (slice.chars().count() as f32) * 6.0);
    assert!(lines.len() >= 3);
    for l in &lines {
        assert!(!l.is_empty());
        assert!((l.chars().count() as f32) * 6.0 <= 100.0 + 1e-3);
    }

    let eff = TextEffect::Outline {
        color: Rgba32::BLACK,
        thickness: 2.0,
    };
    assert_eq!(eff.pass_offsets().count(), 8);
}

#[test]
fn tilemap_culls_offscreen_tiles_and_computes_uv_rects() {
    let mut map_data = [0u16; 16 * 16];
    // Mark a 2x2 block of solid tile 1 & 2 at (col=3..=4, row=2..=3)
    map_data[2 * 16 + 3] = 1;
    map_data[2 * 16 + 4] = 2;
    map_data[3 * 16 + 3] = 3;
    map_data[3 * 16 + 4] = 0; // empty tile must be skipped!

    let tilemap = TileMap::new(16, 16, 16, 16, 8, &map_data);
    let bounds = tilemap.visible_bounds(32.0, 16.0, 64.0, 48.0);
    assert_eq!(bounds, (2, 1, 6, 4));
    assert_eq!(tilemap.tile_uv(1), Some([0, 0, 16, 16]));
    assert_eq!(tilemap.tile_uv(0), None);
    assert_eq!(tilemap.tile_uv(2), Some([16, 0, 32, 16]));

    let tex = TextureInfo {
        padded_w: 128,
        padded_h: 128,
        content_w: 128,
        content_h: 128,
        tex0: 0x5555,
        psm: PixelStorageMode::Psmt8,
        tbp: 300,
        cbp: 400,
        blocks: 32,
        pinned: false,
    };
    let ui = UiContext::new(640.0, 448.0);
    let mut pkt = GifPacket::<256>::new();
    let drawn = tilemap.emit_visible(&mut pkt, &ui, &tex, 32.0, 16.0, 64.0, 48.0, Rgba32::WHITE, |_| {});
    assert_eq!(drawn, 3, "only the 3 non-zero visible tiles should emit sprites");
}

#[test]
fn collision_guards_negative_radii_zero_rays_and_draw2d_circle_large_n() {
    use ps2_engine::collision::{Aabb, BoundingSphere, Ray};
    use ps2_vu::math::Vec4;

    let box_a = Aabb::new([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
    assert!(!box_a.intersects_sphere(BoundingSphere::new(Vec4::point(0.0, 0.0, 0.0), -0.5)));
    let s1 = BoundingSphere::new(Vec4::point(0.0, 0.0, 0.0), 2.0);
    let s2 = BoundingSphere::new(Vec4::point(0.0, 0.0, 0.0), -1.0);
    assert!(!s1.intersects(s2));
    assert!(box_a
        .intersect_ray(Ray::new(Vec4::point(0.0, 0.0, -5.0), Vec4::dir(0.0, 0.0, 0.0)))
        .is_none());

    let mut pkt = GifPacket::<256>::new();
    let ui = UiContext::new(640.0, 448.0);
    Draw2d::emit_circle(&mut pkt, &ui, 320.0, 224.0, 40.0, 48, Rgba32::WHITE, false, BlendMode::Alpha);
    assert!(pkt.len() > 48);
}
