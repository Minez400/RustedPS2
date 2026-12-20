use ps2_engine::camera::Camera;
use ps2_engine::clipper::{clip_triangle_near_and_guard, ClipVert};
use ps2_engine::world_renderer::{is_face_front_facing, max_z_for_psm, CUBE_FACES};
use ps2_formats::PixelStorageMode;
use ps2_vu::math::{Mat4, Vec4};

#[test]
fn depth_z_scale_matches_16bit_and_24bit_zbuffer_limits() {
    assert_eq!(max_z_for_psm(PixelStorageMode::Psmz16s), 65_535.0);
    assert_eq!(max_z_for_psm(PixelStorageMode::Psmz24), 16_777_215.0);
}

#[test]
fn perspective_culling_accepts_front_faces_and_rejects_back_faces_off_axis() {
    let cam = Camera::new(
        Vec4::point(0.0, 0.85, 6.2),
        Vec4::point(0.0, -0.1, 0.0),
        640.0 / 448.0,
    );
    let view = cam.view_matrix();
    let mv_center = view;
    assert!(is_face_front_facing(&mv_center, &CUBE_FACES[0])); // +Z front face
    assert!(!is_face_front_facing(&mv_center, &CUBE_FACES[1])); // -Z back face
    assert!(!is_face_front_facing(&mv_center, &CUBE_FACES[5])); // -Y bottom face

    // Off-axis left cube: its +X side face points toward the camera at x=0 under perspective!
    let mv_left = view.mul_mat4(&Mat4::translation(-3.0, 0.0, 0.0));
    assert!(is_face_front_facing(&mv_left, &CUBE_FACES[2]));
    assert!(!is_face_front_facing(&mv_left, &CUBE_FACES[3]));
}

#[test]
fn clipper_slices_triangle_crossing_near_plane_without_nan_or_overflow() {
    let tri = [
        ClipVert {
            clip: Vec4::new(-0.4, -0.4, 0.2, 0.5),
            uv: [0.0, 0.0],
        },
        ClipVert {
            clip: Vec4::new(0.4, -0.4, 0.2, 0.5),
            uv: [1.0, 0.0],
        },
        ClipVert {
            clip: Vec4::new(0.0, 1.0, -2.0, -0.5),
            uv: [0.5, 1.0],
        },
    ];
    let mut out = [ClipVert::ZERO; 9];
    let count = clip_triangle_near_and_guard(tri, &mut out);
    assert!((4..=9).contains(&count), "got count={}", count);
    for v in &out[..count] {
        assert!(v.clip.w >= 0.05);
    }
}

#[test]
fn sprite_quad_restores_depth_always_and_programs_tex1_1() {
    use ps2_engine::sprite::{emit_sprite_quad_flushed, SpriteParams};
    use ps2_engine::texture::TextureInfo;
    use ps2_engine::ui::UiContext;
    use ps2_hal::gs_regs::{GsReg, GsTestConfig};
    use ps2_hal::gif::GifPacket;

    let mut pkt = GifPacket::<128>::new();
    let ui = UiContext::new(640.0, 448.0);
    let tex = TextureInfo {
        tex0: 0x100,
        tbp: 0,
        padded_w: 64,
        padded_h: 64,
        content_w: 64,
        content_h: 64,
        psm: PixelStorageMode::Psmt8,
        cbp: 0,
        blocks: 16,
        pinned: false,
    };
    emit_sprite_quad_flushed(&mut pkt, &ui, &tex, SpriteParams::at(10.0, 10.0), |_| {});
    let qwords = pkt.finish_eop();
    let ad_pairs: Vec<(u64, u64)> = qwords.iter().skip(1).map(|q| (q.lo(), q.hi())).collect();
    assert!(ad_pairs.iter().any(|&(_, reg)| reg == GsReg::Tex1_1 as u64));
    let last_test1 = ad_pairs
        .iter()
        .rev()
        .find(|&&(_, reg)| reg == GsReg::Test1 as u64)
        .map(|&(val, _)| val);
    assert_eq!(last_test1, Some(GsTestConfig::DEPTH_ALWAYS.encode()));
}

#[test]
fn pad_ports_above_1_do_not_alias_port1() {
    use ps2_engine::app::{AppConfig, Ps2App};
    use ps2_io::pad::{PadButtons, PadState};

    let mut app = Ps2App::init(AppConfig::default());
    let mut p1 = PadState::new();
    p1.update_synthetic(PadButtons::CROSS, [128, 128], [128, 128]);
    app.set_pad_state(1, p1);
    assert!(app.pad(1).is_connected());
    assert!(!app.pad(2).is_connected());
}

#[test]
fn camera_vertical_look_and_far_plane_clipper_are_stable() {
    let cam_down = Camera::new(
        Vec4::point(0.0, 10.0, 0.0),
        Vec4::point(0.0, 0.0, 0.0),
        640.0 / 448.0,
    );
    let view = cam_down.view_matrix();
    for col in &view.cols {
        assert!(col.x.is_finite() && col.y.is_finite() && col.z.is_finite() && col.w.is_finite());
    }
    assert!(view.cols[0].x.abs() > 0.5 || view.cols[0].z.abs() > 0.5);

    let cam_same = Camera::new(
        Vec4::point(3.0, 4.0, 5.0),
        Vec4::point(3.0, 4.0, 5.0),
        1.0,
    );
    let view_same = cam_same.view_matrix();
    assert!(view_same.cols[0].x.is_finite() && view_same.cols[2].z.is_finite());

    let far_tri = [
        ClipVert {
            clip: Vec4::new(-1.0, -1.0, 1.0, 2.0),
            uv: [0.0, 0.0],
        },
        ClipVert {
            clip: Vec4::new(1.0, -1.0, 1.0, 2.0),
            uv: [1.0, 0.0],
        },
        ClipVert {
            clip: Vec4::new(0.0, 1.0, 5.0, 2.0), // z > w -> clipped against Far plane
            uv: [0.5, 1.0],
        },
    ];
    let mut out = [ClipVert::ZERO; 9];
    let count = clip_triangle_near_and_guard(far_tri, &mut out);
    assert_eq!(count, 4);
    for v in &out[..count] {
        assert!(v.clip.z <= v.clip.w + 1e-4, "far plane violation: {:?}", v.clip);
    }
}
