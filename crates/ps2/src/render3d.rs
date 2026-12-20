//! High-level `Render3d`, `Camera`, `Lights`, `SceneGraph`, `RenderObject`, and `ShadowProjector`.

use crate::rt;

pub use ps2_engine::camera::Camera;
pub use ps2_engine::camera_ctrl::{CameraCtrl, CameraSnapshot};
pub use ps2_engine::light::{DirectionalLight, LightRig};
pub use ps2_engine::lights_ext::{LightSlot, LightSystem, LightType, MAX_HARDWARE_LIGHTS};
pub use ps2_engine::material::{FogConfig, Material, ShadowMode, ShadowPlaneConfig};
pub use ps2_engine::primitives3d::PrimitiveKind;
pub use ps2_engine::scene_graph::{
    ImmediateVertex, RenderObject, SceneGraph, SceneNodeId, ShadowProjector, Transform3d,
    VertexList,
};
pub use ps2_vu::vu1_shader3d::{Vu1LitConstants, Vu1LitVertex};

/// Ergonomic third-person spring-damped camera with raycast wall avoidance and smooth FOV transitions.
#[derive(Clone, Copy, Debug)]
pub struct FollowCamera {
    inner: ps2_engine::follow_camera::FollowCamera,
}

impl FollowCamera {
    #[inline]
    pub const fn new(offset: [f32; 3]) -> Self {
        Self {
            inner: ps2_engine::follow_camera::FollowCamera::new(offset),
        }
    }

    #[inline]
    pub const fn with_damping(mut self, pos_speed: f32, rot_speed: f32) -> Self {
        self.inner = self.inner.with_damping(pos_speed, rot_speed);
        self
    }

    #[inline]
    pub const fn with_look_offset(mut self, look_offset: [f32; 3]) -> Self {
        self.inner = self.inner.with_look_offset(look_offset);
        self
    }

    #[inline]
    pub fn set_fov_target(&mut self, fov_deg: f32) {
        self.inner.set_fov_target(fov_deg);
    }

    #[inline]
    pub fn snap(&mut self, target_pos: impl Into<[f32; 3]>, target_yaw: f32) {
        self.inner.snap(target_pos.into(), target_yaw);
    }

    #[inline]
    pub fn position(&self) -> [f32; 3] {
        self.inner.cur_pos
    }

    /// Advances the follow camera and applies it to the active scene camera.
    pub fn update(
        &mut self,
        target_pos: impl Into<[f32; 3]>,
        target_yaw: f32,
        dt: f32,
        avoid_walls: bool,
    ) {
        let p = target_pos.into();
        rt::with_app(|app| {
            self.inner
                .step(&app.world, &mut app.camera, p, target_yaw, dt, avoid_walls, None);
        });
    }

    /// Advances the follow camera while ignoring `ignore_entity` during wall-avoidance raycasts.
    pub fn update_ignoring(
        &mut self,
        target_pos: impl Into<[f32; 3]>,
        target_yaw: f32,
        dt: f32,
        avoid_walls: bool,
        ignore_entity: ps2_engine::ecs::EntityId,
    ) {
        let p = target_pos.into();
        rt::with_app(|app| {
            self.inner.step(
                &app.world,
                &mut app.camera,
                p,
                target_yaw,
                dt,
                avoid_walls,
                Some(ignore_entity),
            );
        });
    }
}

/// Immediate 3D rendering, camera, and VU1 submission facade (`Render3d`).
pub struct Render3d;

impl Render3d {
    #[inline]
    pub fn set_view(fov_deg: f32, near: f32, far: f32) {
        rt::with_app(|app| app.set_view(fov_deg, near, far));
    }

    #[inline]
    pub fn orbit_camera(yaw_rad: f32, pitch_rad: f32) {
        rt::with_app(|app| app.orbit_camera(yaw_rad, pitch_rad));
    }

    #[inline]
    pub fn turn_camera(yaw_rad: f32, pitch_rad: f32) {
        rt::with_app(|app| app.turn_camera(yaw_rad, pitch_rad));
    }

    #[inline]
    pub fn pan_camera(dx: f32, dy: f32) {
        rt::with_app(|app| app.pan_camera(dx, dy));
    }

    #[inline]
    pub fn dolly_camera(dist: f32) {
        rt::with_app(|app| app.dolly_camera(dist));
    }

    #[inline]
    pub fn submit_vu1_batch(consts: &Vu1LitConstants, verts: &[Vu1LitVertex], prim_bits: u16) {
        rt::with_app(|app| app.submit_vu1_lit_batch(consts, verts, prim_bits));
    }
}
