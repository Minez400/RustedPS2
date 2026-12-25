# 3D AABB Physics (`ps2::physics`)

`In prelude` (`use ps2::prelude::*;`) · Also available via `use ps2::physics::*;`

Zero-allocation 3D AABB physics engine with axis-by-axis solid collision resolution (`X → Z → Y`) via 1D swept AABB (preventing high-speed tunneling), automatic trigger collection (coins, checkpoints, portals), and raycasting with exact face normals.

---

## When to Use

- Character movement in 3D platformers, action, and exploration games (`move_and_slide`).
- Detect item pickups, hazard zones, and checkpoints without blocking motion (`Collider::trigger`).
- Wall-avoiding cameras, enemy line-of-sight, or hitscan projectiles (`raycast_world_ignoring`).

---

## Example

```rust
use ps2::prelude::*;

let floor = Entity::plane([0.0, 0.0, 0.0], [16.0, 16.0])
    .tint(rgb(60, 80, 120))
    .collider(Collider::solid_box([16.0, 0.5, 16.0]))
    .spawn();

let coin = Entity::sphere([2.0, 0.8, 0.0], 0.4)
    .tint(YELLOW)
    .collider(Collider::trigger([0.6, 0.6, 0.6]))
    .spawn();

let player = Entity::box_mesh([0.0, 1.0, 0.0], [0.8, 1.2, 0.8])
    .tint(CYAN)
    .collider(Collider::solid_box([0.8, 1.2, 0.8]))
    .spawn();

// Physics step
let res = move_and_slide(player, Vec3::new(vx * dt(), vy * dt(), vz * dt()));
if res.grounded {
    vy = 0.0;
}
if res.hit_ceiling && vy > 0.0 {
    vy = 0.0;
}
if res.triggers.contains(&Some(coin)) {
    coin.despawn();
}

// Raycast ignoring the player entity
if let Some(hit) = raycast_world_ignoring(eye, forward, 15.0, 0xFF, player) {
    let _impact = hit.point;
    let _normal = hit.normal;
}
```

---

## API Reference

### Colliders

| Function / Method | Description | Quick Example |
|---|---|---|
| `Collider::solid_box(size)` | Creates a solid AABB collider with full extents `[w, h, d]`. | `Collider::solid_box([1.0, 2.0, 1.0])` |
| `Collider::trigger(size)` | Creates a non-solid trigger AABB (populates `SlideResult::triggers` without blocking). | `Collider::trigger([0.8, 0.8, 0.8])` |
| `Collider::none()` | Disables collision for an entity. | `set_collider(id, Collider::none());` |
| `set_collider(id, col)` | Attaches or replaces the `Collider` on an existing entity. | `set_collider(player, col);` |
| `collider_of(id) -> Collider` | Returns the current `Collider` of an entity. | `let c = collider_of(player);` |

### Movement & Raycasting

| Function | Description | Quick Example |
|---|---|---|
| `move_and_slide(id, delta) -> SlideResult` | Moves `id` by `delta` (`[f32; 3]` or `Vec3`), resolving solids along `X → Z → Y` and collecting triggers. | `let r = move_and_slide(p, vel * dt());` |
| `raycast_world(origin, dir, max_dist, layer_mask) -> Option<RayHit>` | Casts a ray against solid colliders matching `layer_mask`. | `raycast_world(o, d, 20.0, 0xFF)` |
| `raycast_world_ignoring(origin, dir, max_dist, layer_mask, ignore) -> Option<RayHit>` | Same as `raycast_world`, skipping one entity (e.g. the player). | `raycast_world_ignoring(eye, d, 12.0, 0xFF, p)` |

### Return Types (`SlideResult` & `RayHit`)

| Type | Key Fields | Description |
|---|---|---|
| `SlideResult` | `grounded: bool`, `hit_ceiling: bool`, `hit_wall: bool`, `triggers: [Option<EntityId>; N]` | Reports floor/ceiling/wall contact and any triggers overlapped during the step. |
| `RayHit` | `entity: EntityId`, `distance: f32`, `point: [f32; 3]`, `normal: [f32; 3]` | Hit entity, ray distance, exact world impact point, and surface normal. |

> **Debug Tip:** Call `Debug::draw_colliders(true)` (see [Particles, Video, Debug & HW](particles-video-debug-hw.md)) to render all active AABBs as 3D wireframes.

---

> **See also:** [3D World](world-and-3d.md) · [Lighting & Camera](lights-camera-fog.md) · [Math](math.md) · [API Index](README.md)
