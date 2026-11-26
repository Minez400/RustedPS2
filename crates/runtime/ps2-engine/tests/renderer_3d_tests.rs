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
            clip: Vec4::new(-1.0, -1.0, 0.5, 0.5),
            uv: [0.0, 0.0],
        },
        ClipVert {
            clip: Vec4::new(1.0, -1.0, 0.5, 0.5),
            uv: [1.0, 0.0],
        },
        ClipVert {
            clip: Vec4::new(0.0, 1.0, -2.0, -0.5),
            uv: [0.5, 1.0],
        },
    ];
    let mut out = [ClipVert::ZERO; 9];
    let count = clip_triangle_near_and_guard(tri, &mut out);
    assert!((4..=9).contains(&count));
    for v in &out[..count] {
        assert!(v.clip.w >= 0.05);
    }
}
