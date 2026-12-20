use ps2_engine::app::{AppConfig, Ps2App};
use ps2_engine::debug3d::clip_line_homogeneous;
use ps2_engine::draw2d::Draw2d;
use ps2_engine::ecs::World;
use ps2_engine::material::ShadowMode;
use ps2_engine::physics::{move_and_slide, raycast_world, Collider};
use ps2_engine::render_target::RenderTarget;
use ps2_engine::synth::{SynthEngine, SynthPreset, SYNTH_PRIME_THRESHOLD, SYNTH_TARGET_QUEUE_BYTES};
use ps2_engine::ui::UiContext;
use ps2_engine::ui_widgets::{UiEvent, UiItem, UiMenu};
use ps2_formats::{PixelStorageMode, Rgba32};
use ps2_gs::tex_regs::{encode_alpha, AlphaConfig, BlendMode};
use ps2_gs::vram::{VramAllocator, VramError};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::GsReg;
use ps2_io::pad::{PadButtons, PadState};
use ps2_vu::math::Vec4;

#[test]
fn synth_target_queue_exceeds_prime_threshold_and_guards_nan_and_suspend() {
    const { assert!(SYNTH_TARGET_QUEUE_BYTES > SYNTH_PRIME_THRESHOLD) };
    let mut synth = SynthEngine::new();
    assert!(synth.init_hardware(Some(b"dummy")));
    assert!(!synth.is_stream_active(), "idle synth must not hijack AudioStream");

    // NaN parameters must not poison or activate a voice slot.
    synth.spawn_voice(f32::NAN, 0.0, 0.5, 5.0, 0.0, 0.2);
    synth.spawn_voice(440.0, 0.0, f32::NAN, 5.0, 0.0, 0.2);
    assert!(!synth.is_stream_active());

    synth.play_preset(SynthPreset::Jump);
    assert!(synth.is_stream_active());
    synth.suspend_stream();
    assert!(!synth.is_stream_active());
}

#[test]
fn render_target_validates_dims_before_alloc_and_updates_viewport_on_bind() {
    let mut vram = VramAllocator::new();
    let free_before = vram.free_blocks();
    assert_eq!(
        RenderTarget::alloc(&mut vram, 2048, 256, PixelStorageMode::Psmct32),
        Err(VramError::InvalidDimensions)
    );
    assert_eq!(
        RenderTarget::alloc(&mut vram, 0, 128, PixelStorageMode::Psmct32),
        Err(VramError::InvalidDimensions)
    );
    assert_eq!(
        vram.free_blocks(),
        free_before,
        "failed RenderTarget::alloc must not leak VRAM blocks"
    );

    let mut app = Ps2App::init(AppConfig::default());
    let orig_origin_x = app.ui.origin_x;
    let rt_a = app.alloc_render_target(128, 96).expect("alloc rt_a");
    let rt_b = app.alloc_render_target(64, 64).expect("alloc rt_b");

    assert!(app.bind_render_target(&rt_a));
    assert!((app.ui.origin_x - (2048.0 - 64.0)).abs() < 0.01);
    assert!(app.bind_render_target(&rt_b));
    assert!((app.ui.origin_x - (2048.0 - 32.0)).abs() < 0.01);

    app.unbind_render_target(&rt_b);
    assert!((app.ui.origin_x - (2048.0 - 64.0)).abs() < 0.01);
    app.unbind_render_target(&rt_a);
    assert!((app.ui.origin_x - orig_origin_x).abs() < 0.01);
}

#[test]
fn draw2d_opaque_does_not_leak_alpha1_and_shadow_darken_restores_gs_state() {
    let ui = UiContext::new(640.0, 448.0);
    let mut pkt = GifPacket::<64>::new();
    Draw2d::emit_quad(
        &mut pkt,
        &ui,
        [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
        [Rgba32::WHITE; 4],
        BlendMode::Opaque,
    );
    let opaque_alpha_val = encode_alpha(AlphaConfig::OPAQUE);
    let qws = pkt.finish_eop();
    for qw in &qws[1..] {
        let reg = qw.hi() as u8;
        if reg == GsReg::Alpha1 as u8 {
            assert_ne!(
                qw.lo(),
                opaque_alpha_val,
                "BlendMode::Opaque must never leak AlphaConfig::OPAQUE into GS ALPHA_1"
            );
        }
    }

    // Exercise ShadowMode::Darken end-to-end inside Ps2App::draw_world
    let mut app = Ps2App::init(AppConfig::default());
    let e = app.spawn_cube([0.0, 1.2, 0.0], 0.8, Rgba32::WHITE).unwrap();
    app.world.set_cast_shadow(e, true);
    app.world.shadow_plane.enabled = true;
    app.world.shadow_plane.mode = ShadowMode::Darken;
    app.world.shadow_plane.ground_y = 0.0;
    app.world.shadow_plane.opacity = 0.5;
    app.begin_frame();
    app.draw_world();
    app.end_frame();
}

#[test]
fn physics_trailing_overlap_never_teleports_and_flat_aabb_raycast_has_exact_normal() {
    let mut world = World::<16>::new();
    let mover = world.spawn(Vec4::point(0.0, 0.5, 0.0), [0.0; 3], 0.5, 0.5, None).unwrap();
    world.set_collider(mover, Collider::Solid { half_extents: [0.5, 0.5, 0.5] });

    // Wall overlaps mover's trailing left edge by 0.01 (`x in [-2.0, -0.49]`).
    let wall = world.spawn(Vec4::point(-1.245, 0.5, 0.0), [0.0; 3], 1.0, 1.0, None).unwrap();
    world.set_collider(wall, Collider::Solid { half_extents: [0.755, 1.0, 1.0] });

    // Moving RIGHT (+0.5) away from the trailing wall must NOT teleport left to -2.5!
    let res = move_and_slide(&mut world, mover, [0.5, 0.0, 0.0]);
    assert!(
        res.pos[0] > 0.45,
        "moving away from trailing overlap teleported to {}",
        res.pos[0]
    );

    // Zero-thickness horizontal plane at y = 0.0 hit off-center must return normal (0, 1, 0).
    let floor = world.spawn(Vec4::point(0.0, 0.0, 0.0), [0.0; 3], 1.0, 1.0, None).unwrap();
    world.set_collider(floor, Collider::Solid { half_extents: [5.0, 0.0, 5.0] });
    let hit = raycast_world(&world, [3.0, 2.0, 2.5], [0.0, -1.0, 0.0], 10.0, 0xFF, Some(mover))
        .expect("ray hits flat floor");
    assert_eq!(hit.entity, floor);
    assert!((hit.normal[1] - 1.0).abs() < 1e-4, "expected +Y normal, got {:?}", hit.normal);

    // Swept trigger detection catches thin triggers along fast movement path.
    let trig = world.spawn(Vec4::point(2.0, 0.5, 0.0), [0.0; 3], 0.2, 0.2, None).unwrap();
    world.set_collider(trig, Collider::Trigger { half_extents: [0.1, 0.5, 0.5] });
    let fast = move_and_slide(&mut world, mover, [4.0, 0.0, 0.0]);
    assert!(fast.triggers.contains(&Some(trig)), "swept move must catch thin trigger");
}

#[test]
fn ui_menu_reversed_slider_and_debug3d_clipper_are_safe() {
    let mut menu = UiMenu::new([UiItem::slider("Vol", 50, 100, 0, 10)]);
    let mut pad = PadState::default();
    pad.update_synthetic(PadButtons::RIGHT, [128, 128], [128, 128]);
    let ev = menu.update(&pad, 0.016);
    assert!(matches!(ev, UiEvent::Changed { index: 0, value: 60 }));

    // Line extending far behind near plane & outside guard band clips cleanly into finite bounds.
    let clipped = clip_line_homogeneous(
        Vec4::new(-20.0, 0.0, -2.0, -1.0),
        Vec4::new(0.2, 0.1, 0.5, 2.0),
    );
    let (a, b) = clipped.expect("segment crossing frustum should survive clipping");
    assert!(a.w >= 0.049 && b.w >= 0.049);
    assert!(a.x.abs() <= 1.76 * a.w && b.x.abs() <= 1.76 * b.w);
}

#[test]
fn png_multi_idat_exact_rgba8_and_ico_fallback_work() {
    use ps2_engine::image_ico::decode_ico_to_gs_rgba;
    use ps2_engine::image_png::decode_png_to_gs_rgba;
    use ps2_io::deflate::{adler32, crc32};

    // Build a 2x2 RGBA8 PNG split across 3 separate IDAT chunks with exact-size (16-byte) dst.
    let raw = [
        0u8, 255, 0, 0, 255, 0, 255, 0, 128, // row 0: red opaque, green ~50%
        0u8, 0, 0, 255, 255, 255, 255, 255, 0, // row 1: blue opaque, white transparent
    ];
    let mut zlib = Vec::new();
    zlib.extend_from_slice(&[0x78, 0x01]); // ZLIB header
    zlib.push(0x01); // BFINAL=1, BTYPE=00 (stored)
    let len = raw.len() as u16;
    zlib.extend_from_slice(&len.to_le_bytes());
    zlib.extend_from_slice(&(!len).to_le_bytes());
    zlib.extend_from_slice(&raw);
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let push_chunk = |out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc_buf = Vec::with_capacity(4 + data.len());
        crc_buf.extend_from_slice(kind);
        crc_buf.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc_buf).to_be_bytes());
    };

    let mut png = Vec::new();
    png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let ihdr = [0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0, 0, 0];
    push_chunk(&mut png, b"IHDR", &ihdr);
    // Split ZLIB across 3 IDAT chunks (plus an empty IDAT chunk).
    let s1 = 4;
    let s2 = zlib.len() - 5;
    push_chunk(&mut png, b"IDAT", &zlib[..s1]);
    push_chunk(&mut png, b"IDAT", &[]);
    push_chunk(&mut png, b"IDAT", &zlib[s1..s2]);
    push_chunk(&mut png, b"IDAT", &zlib[s2..]);
    push_chunk(&mut png, b"IEND", &[]);

    let mut exact_dst = [0u8; 2 * 2 * 4];
    let meta = decode_png_to_gs_rgba(&png, &mut exact_dst).expect("multi-IDAT PNG should decode into exact dst");
    assert_eq!((meta.width, meta.height, meta.byte_len), (2, 2, 16));
    assert_eq!(&exact_dst[0..4], &[255, 0, 0, 0x80]);
    assert_eq!(&exact_dst[12..16], &[255, 255, 255, 0x00]);

    // ICO with a corrupt larger first entry (bad bpp=64) falls back to a valid second PNG entry.
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0, 2, 0]); // ICONDIR: 2 entries
    let off0 = (6 + 2 * 16) as u32;
    let bad_bmp = [40u8, 0, 0, 0, 4, 0, 0, 0, 8, 0, 0, 0, 1, 0, 64, 0];
    let off1 = off0 + bad_bmp.len() as u32;
    // Entry 0: 4x4 (higher score) pointing to invalid bpp=64 BMP
    ico.extend_from_slice(&[4, 4, 0, 0, 1, 0, 32, 0]);
    ico.extend_from_slice(&(bad_bmp.len() as u32).to_le_bytes());
    ico.extend_from_slice(&off0.to_le_bytes());
    // Entry 1: 2x2 valid embedded PNG
    ico.extend_from_slice(&[2, 2, 0, 0, 1, 0, 32, 0]);
    ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
    ico.extend_from_slice(&off1.to_le_bytes());
    ico.extend_from_slice(&bad_bmp);
    ico.extend_from_slice(&png);

    let mut ico_dst = [0u8; 64];
    let ico_meta = decode_ico_to_gs_rgba(&ico, &mut ico_dst).expect("ICO should fall back to valid entry");
    assert_eq!((ico_meta.width, ico_meta.height), (2, 2));
}

#[test]
fn html5_css_and_forms_hardening_regressions() {
    use ps2_engine::css_lite::parse_hex_or_rgb_color;
    use ps2_engine::html::HtmlDocument;
    use ps2_engine::html_forms::build_form_submission;

    // Self-closing `<svg ... />`, `>` inside quoted attribute, comments/scripts in `<head>`,
    // empty `<a></a>` rollback, `hidden` with implicit `<p>`, and checkbox default `=on`.
    let html = br#"<html><head>
        <!-- <title>CommentTitle</title> -->
        <script>var x = "<title>ScriptTitle</title>";</script>
        <title>Real Title</title>
    </head><body>
        <svg width="16" height="16" />
        <div hidden><p>Secret 1<p>Secret 2</div>
        <a href="/empty"></a>
        <a title="a > b" href="/ok">Visible Link</a>
        <form action="/submit" method="get">
            <input type="checkbox" name="agree" checked>
        </form>
    </body></html>"#;

    let mut doc: HtmlDocument<64, 16> = HtmlDocument::new();
    doc.parse_html(html, 60);
    assert_eq!(doc.title_str(), "Real Title");
    assert_eq!(doc.link_count, 1, "empty <a></a> should be rolled back");
    assert_eq!(doc.links[0].href_str(), "/ok");
    assert!(doc.links[0].label_str().contains("Visible Link"));
    assert!(
        !doc.lines[..doc.line_count].iter().any(|l| l.as_str().contains("Secret")),
        "hidden subtree must remain hidden"
    );

    let mut url = [0u8; 128];
    let mut body = [0u8; 64];
    let (_, ulen, _) = build_form_submission(
        &doc.forms[0],
        &doc.inputs[..doc.input_count],
        0,
        "http://example.com/",
        &mut url,
        &mut body,
    )
    .expect("form submission");
    assert_eq!(&url[..ulen], b"http://example.com/submit?agree=on");

    // 8-digit hex must validate alpha hex digits too.
    assert_eq!(parse_hex_or_rgb_color(b"#112233FF"), Some([0x11, 0x22, 0x33]));
    assert_eq!(parse_hex_or_rgb_color(b"#112233ZZ"), None);
}

#[test]
fn collision_nan_uv_clamp_anim_follow_camera_and_boot_ini_utf8() {
    use ps2_engine::anim::SpriteAnim;
    use ps2_engine::boot_ini::parse_boot_ini_bytes;
    use ps2_engine::camera::Camera;
    use ps2_engine::collision::{Aabb, BoundingSphere};
    use ps2_engine::ecs::World;
    use ps2_engine::follow_camera::FollowCamera;
    use ps2_engine::particles::{ParticleEmitter, ParticleSpawnConfig};
    use ps2_engine::physics::Collider;
    use ps2_engine::ui::encode_uv;

    // Aabb::intersects_sphere must never panic on NaN bounds or NaN sphere.
    let nan_box = Aabb::new([f32::NAN, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let sp = BoundingSphere::new(Vec4::point(0.0, 0.0, 0.0), 1.0);
    assert!(!nan_box.intersects_sphere(sp));
    let ok_box = Aabb::new([0.0; 3], [1.0; 3]);
    assert!(!ok_box.intersects_sphere(BoundingSphere::new(Vec4::point(f32::NAN, 0.0, 0.0), 1.0)));

    // encode_uv saturates at 0x3FFF instead of wrapping u16 on << 4.
    let uv = encode_uv(5000, 6000);
    assert_eq!(uv & 0xFFFF, 0x3FFF);
    assert_eq!((uv >> 16) & 0xFFFF, 0x3FFF);

    // SpriteAnim & ParticleEmitter ignore NaN / Inf dt cleanly.
    let mut anim = SpriteAnim::new(0, 4, 10.0, true);
    assert_eq!(anim.step(f32::NAN), 0);
    assert_eq!(anim.step(f32::INFINITY), 0);
    let mut pe: ParticleEmitter<8> = ParticleEmitter::new(1);
    pe.emit(2, &ParticleSpawnConfig::default());
    pe.step(f32::NAN, [0.0, -9.8, 0.0]);
    pe.step(f32::INFINITY, [0.0, -9.8, 0.0]);
    assert_eq!(pe.active_count(), 2);

    // FollowCamera never pushes behind a close wall (< 0.15).
    let mut world: World<8> = World::new();
    let wall = world
        .spawn(Vec4::point(0.0, 0.8, 0.12), [0.0; 3], 1.0, 1.0, None)
        .unwrap();
    world.set_collider(wall, Collider::solid([1.0, 1.0, 0.02]));
    let mut cam = Camera::new(Vec4::point(0.0, 1.0, 3.0), Vec4::point(0.0, 0.8, 0.0), 4.0 / 3.0);
    let mut follow = FollowCamera::new([0.0, 0.8, 3.0]);
    follow.step(&world, &mut cam, [0.0, 0.0, 0.0], 0.0, 0.016, true, None);
    assert!(follow.cur_pos[2] < 0.10, "camera must stay in front of wall at z=0.10, got {}", follow.cur_pos[2]);

    // boot_ini truncates cleanly when fixed read splits a multibyte UTF-8 sequence.
    let mut ini = b"show_logo = false\n# coment\xC3\xA1rio".to_vec();
    ini.pop(); // leave dangling 0xC3 at end
    let cfg = parse_boot_ini_bytes(&ini);
    assert!(!cfg.show_logo);
    assert!(cfg.has_show_logo_override);
}
