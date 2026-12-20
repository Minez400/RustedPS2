//! 3D entity spawning, transforms, camera helpers, and fast COP1 trig for `ps2::prelude::*`.

use ps2_engine::ecs::EntityId;
use ps2_engine::material::Material;
use ps2_engine::primitives3d::PrimitiveKind;
use ps2_formats::Rgba32;
use ps2_gs::tex_regs::TexFunction;

pub use crate::api_entity::{Entity, EntityEdit, EntityExt};
pub use crate::api_lights::{
    disable_fog, disable_light, disable_shadows, set_ambient_light, set_auto_sort_transparency,
    set_directional_light, set_fog, set_fog_config, set_light_slot, set_light_system,
    set_point_light, set_shadow_light_dir, set_shadow_plane, set_shadows,
};
use crate::api::WHITE;
use crate::rt;

#[inline]
pub fn spawn_cube(pos: impl Into<[f32; 3]>, scale: f32) -> EntityId {
    spawn_colored_cube(pos, scale, WHITE)
}

#[inline]
pub fn spawn_colored_cube(pos: impl Into<[f32; 3]>, scale: f32, tint: Rgba32) -> EntityId {
    let p = pos.into();
    rt::with_app(|app| app.spawn_cube(p, scale, tint).unwrap_or(EntityId::INVALID))
}

#[inline]
pub fn try_spawn_cube(pos: impl Into<[f32; 3]>, scale: f32, tint: Rgba32) -> Option<EntityId> {
    let p = pos.into();
    rt::with_app(|app| app.spawn_cube(p, scale, tint))
}

/// Spawns any [`PrimitiveKind`] with explicit half-extents `scale_xyz`, `color`, and `material`.
#[inline]
pub fn try_spawn_primitive(
    pos: impl Into<[f32; 3]>,
    scale_xyz: impl Into<[f32; 3]>,
    kind: PrimitiveKind,
    color: Rgba32,
    material: Material,
) -> Option<EntityId> {
    let p = pos.into();
    let s = scale_xyz.into();
    rt::with_app(|app| app.spawn_primitive(p, s, kind, color, material))
}

/// Spawns any [`PrimitiveKind`] with explicit half-extents `scale_xyz`, `color`, and `material`.
#[inline]
pub fn spawn_primitive(
    pos: impl Into<[f32; 3]>,
    scale_xyz: impl Into<[f32; 3]>,
    kind: PrimitiveKind,
    color: Rgba32,
    material: Material,
) -> EntityId {
    try_spawn_primitive(pos, scale_xyz, kind, color, material).unwrap_or(EntityId::INVALID)
}

/// Spawns a solid Gouraud box with total dimensions `size = [width, height, depth]`.
#[inline]
pub fn try_spawn_box(
    pos: impl Into<[f32; 3]>,
    size: impl Into<[f32; 3]>,
    color: Rgba32,
) -> Option<EntityId> {
    let s = size.into();
    try_spawn_primitive(
        pos,
        [s[0] * 0.5, s[1] * 0.5, s[2] * 0.5],
        PrimitiveKind::Cube,
        color,
        Material::Solid,
    )
}

/// Spawns a solid Gouraud box with total dimensions `size = [width, height, depth]`.
#[inline]
pub fn spawn_box(pos: impl Into<[f32; 3]>, size: impl Into<[f32; 3]>, color: Rgba32) -> EntityId {
    try_spawn_box(pos, size, color).unwrap_or(EntityId::INVALID)
}

/// Spawns a horizontal solid plane with total dimensions `[width_x, depth_z]` facing `+Y`.
#[inline]
pub fn try_spawn_plane(
    pos: impl Into<[f32; 3]>,
    size_xz: impl Into<[f32; 2]>,
    color: Rgba32,
) -> Option<EntityId> {
    let s = size_xz.into();
    try_spawn_primitive(
        pos,
        [s[0] * 0.5, 1.0, s[1] * 0.5],
        PrimitiveKind::Plane,
        color,
        Material::Solid,
    )
}

/// Spawns a horizontal solid plane with total dimensions `[width_x, depth_z]` facing `+Y`.
#[inline]
pub fn spawn_plane(
    pos: impl Into<[f32; 3]>,
    size_xz: impl Into<[f32; 2]>,
    color: Rgba32,
) -> EntityId {
    try_spawn_plane(pos, size_xz, color).unwrap_or(EntityId::INVALID)
}

/// Spawns a solid vertical cylinder with `radius` and total `height`.
#[inline]
pub fn try_spawn_cylinder(
    pos: impl Into<[f32; 3]>,
    radius: f32,
    height: f32,
    color: Rgba32,
) -> Option<EntityId> {
    try_spawn_primitive(
        pos,
        [radius, height * 0.5, radius],
        PrimitiveKind::DEFAULT_CYLINDER,
        color,
        Material::Solid,
    )
}

/// Spawns a solid vertical cylinder with `radius` and total `height`.
#[inline]
pub fn spawn_cylinder(
    pos: impl Into<[f32; 3]>,
    radius: f32,
    height: f32,
    color: Rgba32,
) -> EntityId {
    try_spawn_cylinder(pos, radius, height, color).unwrap_or(EntityId::INVALID)
}

/// Spawns a solid UV sphere with `radius`.
#[inline]
pub fn try_spawn_sphere(pos: impl Into<[f32; 3]>, radius: f32, color: Rgba32) -> Option<EntityId> {
    try_spawn_primitive(
        pos,
        [radius, radius, radius],
        PrimitiveKind::DEFAULT_SPHERE,
        color,
        Material::Solid,
    )
}

/// Spawns a solid UV sphere with `radius`.
#[inline]
pub fn spawn_sphere(pos: impl Into<[f32; 3]>, radius: f32, color: Rgba32) -> EntityId {
    try_spawn_sphere(pos, radius, color).unwrap_or(EntityId::INVALID)
}

#[inline]
pub fn despawn(id: EntityId) -> bool {
    rt::with_app(|app| app.despawn(id))
}

#[inline]
pub fn is_alive(id: EntityId) -> bool {
    rt::with_app(|app| app.is_alive(id))
}

#[inline]
pub fn clear_world() {
    rt::with_app(|app| app.clear_world());
}

#[inline]
pub fn rotate(id: EntityId, rx: f32, ry: f32, rz: f32) {
    rt::with_app(|app| app.rotate_entity(id, rx, ry, rz));
}

#[inline]
pub fn move_by(id: EntityId, dx: f32, dy: f32, dz: f32) {
    rt::with_app(|app| app.move_entity(id, dx, dy, dz));
}

#[inline]
pub fn get_pos(id: EntityId) -> Option<[f32; 3]> {
    rt::with_app(|app| app.entity_pos(id))
}

#[inline]
pub fn set_pos(id: EntityId, pos: impl Into<[f32; 3]>) {
    let p = pos.into();
    rt::with_app(|app| app.set_entity_pos(id, p));
}

#[inline]
pub fn get_rot(id: EntityId) -> Option<[f32; 3]> {
    rt::with_app(|app| app.entity_rot(id))
}

#[inline]
pub fn set_rot(id: EntityId, rot: impl Into<[f32; 3]>) {
    let r = rot.into();
    rt::with_app(|app| app.set_entity_rot(id, r));
}

#[inline]
pub fn set_scale(id: EntityId, scale: f32) {
    rt::with_app(|app| app.set_entity_scale(id, scale));
}

#[inline]
pub fn set_scale_xyz(id: EntityId, scale: impl Into<[f32; 3]>) {
    let s = scale.into();
    rt::with_app(|app| app.set_entity_scale_xyz(id, s));
}

#[inline]
pub fn get_scale_xyz(id: EntityId) -> Option<[f32; 3]> {
    rt::with_app(|app| app.entity_scale_xyz(id))
}

#[inline]
pub fn set_material(id: EntityId, material: Material) {
    rt::with_app(|app| app.world.set_material(id, material));
}

#[inline]
pub fn set_tex_function(id: EntityId, tfx: TexFunction) {
    rt::with_app(|app| app.world.set_tex_function(id, tfx));
}

#[inline]
pub fn set_cast_shadow(id: EntityId, casts: bool) {
    rt::with_app(|app| app.world.set_cast_shadow(id, casts));
}

#[inline]
pub fn set_visible(id: EntityId, visible: bool) {
    rt::with_app(|app| app.set_entity_visible(id, visible));
}

#[inline]
pub fn set_tint(id: EntityId, tint: Rgba32) {
    rt::with_app(|app| app.set_entity_tint(id, tint));
}

#[inline]
pub fn entities_overlap(a: EntityId, b: EntityId) -> bool {
    rt::with_app(|app| app.entities_overlap(a, b))
}

/// Projects a 3D world position onto 2D screen coordinates (`None` if behind the camera near plane).
#[inline]
pub fn project_to_screen(pos: impl Into<[f32; 3]>) -> Option<[f32; 2]> {
    let p = pos.into();
    rt::with_app(|app| {
        let (w, h) = app.resolution().dimensions();
        app.camera
            .project_point(p, w as f32, h as f32)
            .map(|pt| [pt[0], pt[1]])
    })
}

#[inline]
pub fn sin(rad: f32) -> f32 {
    ps2_vu::trig::sin_f32(rad)
}

#[inline]
pub fn cos(rad: f32) -> f32 {
    ps2_vu::trig::cos_f32(rad)
}

#[inline]
pub fn set_camera(pos: impl Into<[f32; 3]>, target: impl Into<[f32; 3]>) {
    let p = pos.into();
    let t = target.into();
    rt::with_app(|app| app.camera.look_at(p, t));
}

/// Sets vertical field of view in degrees (clamped to `15°..=120°`).
#[inline]
pub fn set_camera_fov(fov_y_deg: f32) {
    let rad = fov_y_deg.clamp(15.0, 120.0).to_radians();
    rt::with_app(|app| app.camera.fov_y_rad = rad);
}

#[inline]
pub fn camera_pos() -> [f32; 3] {
    rt::with_app(|app| [app.camera.position.x, app.camera.position.y, app.camera.position.z])
}

#[inline]
pub fn camera_target() -> [f32; 3] {
    rt::with_app(|app| [app.camera.target.x, app.camera.target.y, app.camera.target.z])
}

#[inline]
pub fn set_camera_orbit(target: impl Into<[f32; 3]>, yaw: f32, pitch: f32, distance: f32) {
    let target = target.into();
    let p = pitch.clamp(-1.45, 1.45);
    let d = distance.max(0.5);
    let cp = cos(p);
    let pos = [
        target[0] + d * cp * sin(yaw),
        target[1] + d * sin(p),
        target[2] + d * cp * cos(yaw),
    ];
    set_camera(pos, target);
}
