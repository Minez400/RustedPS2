use core::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use ps2_vu::trig::{
    analog_curve_2d, atan2_f32, damp_f32, exp_neg_f32, lerp_angle_f32, lerp_f32, rsqrt_f32,
};
use ps2_vu::vec::{Quat, Vec2, Vec3};

#[test]
fn rsqrt_and_exp_neg_are_accurate_and_safe() {
    assert!((rsqrt_f32(4.0) - 0.5).abs() < 1e-4);
    assert!((rsqrt_f32(9.0) - (1.0 / 3.0)).abs() < 1e-4);
    assert_eq!(rsqrt_f32(0.0), 0.0);
    assert_eq!(rsqrt_f32(-5.0), 0.0);

    assert!((exp_neg_f32(0.0) - 1.0).abs() < 1e-5);
    assert!((exp_neg_f32(1.0) - 0.367_879).abs() < 2e-3);
    assert!(exp_neg_f32(100.0) <= 1e-5);
}

#[test]
fn atan2_covers_all_four_quadrants_and_origin() {
    assert_eq!(atan2_f32(0.0, 0.0), 0.0);
    assert!((atan2_f32(1.0, 1.0) - FRAC_PI_4).abs() < 0.01);
    assert!((atan2_f32(1.0, 0.0) - FRAC_PI_2).abs() < 0.01);
    assert!((atan2_f32(-1.0, 0.0) + FRAC_PI_2).abs() < 0.01);
    assert!((atan2_f32(0.0, -1.0) - PI).abs() < 0.01);
    assert!((atan2_f32(-1.0, -1.0) + 3.0 * FRAC_PI_4).abs() < 0.01);
}

#[test]
fn lerp_angle_and_frame_rate_independent_damp_work() {
    assert!((lerp_f32(10.0, 20.0, 0.25) - 12.5).abs() < 1e-5);
    // Crossing +/- PI takes the shortest arc (+0.2 rad -> +PI -> -3.04 rad)
    let mid = lerp_angle_f32(PI - 0.1, -PI + 0.1, 0.5);
    assert!(mid.abs() > PI - 0.05);

    // 1 step of 0.1s should closely match 10 steps of 0.01s.
    let one_big = damp_f32(0.0, 10.0, 6.0, 0.1);
    let mut ten_small = 0.0;
    for _ in 0..10 {
        ten_small = damp_f32(ten_small, 10.0, 6.0, 0.01);
    }
    assert!((one_big - ten_small).abs() < 0.05);
}

#[test]
fn vec_and_quat_rotate_and_analog_curve_work() {
    let v2 = Vec2::new(3.0, 4.0);
    assert!((v2.length() - 5.0).abs() < 1e-4);
    assert!((v2.normalize().length() - 1.0).abs() < 1e-4);

    let q = Quat::from_axis_angle(Vec3::Y, FRAC_PI_2);
    let r = q.rotate_vec3(Vec3::Z);
    assert!((r.x - 1.0).abs() < 0.01);
    assert!(r.y.abs() < 0.01);
    assert!(r.z.abs() < 0.01);

    assert_eq!(analog_curve_2d([0.1, 0.05], 0.2, 2.0), [0.0, 0.0]);
    let full = analog_curve_2d([1.0, 0.0], 0.2, 2.0);
    assert!((full[0] - 1.0).abs() < 1e-3);
    let mid = analog_curve_2d([0.6, 0.0], 0.2, 2.0);
    assert!((mid[0] - 0.25).abs() < 0.02);
}

#[test]
fn math_extreme_inputs_never_loop_or_produce_nan() {
    use ps2_vu::math::{Mat4, Vec4};

    // Previously entered an infinite loop on +/-Inf or |diff| >= 2^24 * TAU.
    assert!(lerp_angle_f32(0.0, f32::INFINITY, 0.5).is_finite());
    assert!(lerp_angle_f32(0.0, -f32::INFINITY, 0.5).is_finite());
    assert!(lerp_angle_f32(0.0, 1.0e9, 0.5).is_finite());
    assert_eq!(exp_neg_f32(f32::INFINITY), 0.0);
    assert_eq!(analog_curve_2d([f32::INFINITY, 0.0], 0.1, 2.0), [0.0, 0.0]);

    // Overflow-safe normalization & tiny-scale cofactor normal transform.
    let huge = Vec3::new(1.0e30, 0.0, 0.0).normalize();
    assert!((huge.x - 1.0).abs() < 1e-3 && huge.y.abs() < 1e-3);
    let scaled_v = 2.0 * Vec3::new(1.0, 2.0, 3.0);
    assert_eq!(scaled_v, Vec3::new(2.0, 4.0, 6.0));

    let tiny = Mat4::from_trs_euler([0.0; 3], [0.0; 3], [0.001, 0.001, 0.001]);
    let n = tiny.transform_normal3(Vec4::dir(1.0, 0.0, 0.0));
    assert!((n.x - 1.0).abs() < 1e-3 && n.y.abs() < 1e-3);
}
