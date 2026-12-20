//! `#![no_std]` single-precision math types & helpers (`Vec2`, `Vec3`, `Quat`, `sqrt`, `atan2`, `damp`).

pub use ps2_vu::math::{Frustum, Mat4, Vec4};
pub use ps2_vu::trig::{
    abs_f32 as abs, analog_curve_2d as analog_curve, atan2_f32 as atan2, cos_f32 as cos,
    damp_f32 as damp, exp_neg_f32 as exp_neg, lerp_angle_f32 as lerp_angle, lerp_f32 as lerp,
    rsqrt_f32 as rsqrt, sin_f32 as sin, sqrt_f32 as sqrt, tan_f32 as tan,
};
pub use ps2_vu::vec::{Quat, Vec2, Vec3};
