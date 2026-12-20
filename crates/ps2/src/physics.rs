//! Zero-allocation 3D AABB physics facade (`ps2::physics`).

use ps2_engine::ecs::EntityId;
pub use ps2_engine::physics::{Collider, RayHit, SlideResult};

use crate::rt;

/// Attaches a solid or trigger AABB [`Collider`] to `id`.
#[inline]
pub fn set_collider(id: EntityId, collider: Collider) {
    rt::with_app(|app| app.world.set_collider(id, collider));
}

/// Returns the [`Collider`] currently assigned to `id`.
#[inline]
pub fn collider_of(id: EntityId) -> Collider {
    rt::with_app(|app| app.world.collider(id))
}

/// Moves `id` by `delta` resolving solid AABB collisions axis-by-axis (`X -> Z -> Y`) and collecting triggers.
#[inline]
pub fn move_and_slide(id: EntityId, delta: impl Into<[f32; 3]>) -> SlideResult {
    let d = delta.into();
    rt::with_app(|app| ps2_engine::physics::move_and_slide(&mut app.world, id, d))
}

/// Casts a ray through the active 3D world against solid colliders matching `layer_mask`.
#[inline]
pub fn raycast_world(
    origin: impl Into<[f32; 3]>,
    dir: impl Into<[f32; 3]>,
    max_dist: f32,
    layer_mask: u8,
) -> Option<RayHit> {
    let o = origin.into();
    let d = dir.into();
    rt::with_app(|app| {
        ps2_engine::physics::raycast_world(&app.world, o, d, max_dist, layer_mask, None)
    })
}

/// Same as [`raycast_world`] while ignoring `ignore_entity` (e.g. player capsule when casting from eye).
#[inline]
pub fn raycast_world_ignoring(
    origin: impl Into<[f32; 3]>,
    dir: impl Into<[f32; 3]>,
    max_dist: f32,
    layer_mask: u8,
    ignore_entity: EntityId,
) -> Option<RayHit> {
    let o = origin.into();
    let d = dir.into();
    rt::with_app(|app| {
        ps2_engine::physics::raycast_world(
            &app.world,
            o,
            d,
            max_dist,
            layer_mask,
            Some(ignore_entity),
        )
    })
}
