# 3D Worlds, Lighting, Camera, Physics & Math

> **Imports:** `use ps2::prelude::*;` (advanced 3D/VU1 in `ps2::render3d`, physics in `ps2::physics`, math in `ps2::math`).

Build 60 FPS 3D games over the **EE → VIF1 → VU1 → GS** pipeline with fluent entities, 4 lights, GS fog, planar shadows, AABB physics, and pure `f32` COP1 math.

---

## 1. Spawning Entities, Lighting & Camera

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(resolution = "640x448p", depth = 16)]
fn main() {
    let crate_tex = load_image("crate.png");

    // 4-light system + hardware GS fog + planar ground shadows
    set_light_system(
        LightSystem::new([0.15, 0.17, 0.22])
            .with_light(0, LightSlot::directional([0.4, 0.8, 0.3], rgb(255, 245, 225), 1.0))
            .with_light(1, LightSlot::point([2.0, 2.0, 0.0], ORANGE, 1.0, 9.0)),
    );
    set_fog(rgb(12, 20, 36), 18.0, 65.0);
    set_shadow_plane(0.0, 0.45, ShadowMode::Alpha);
    set_auto_sort_transparency(true);

    // Spawn floor & player under a single lock
    let _floor = Entity::plane([0.0, 0.0, 0.0], [16.0, 16.0])
        .tint(rgb(50, 75, 110))
        .collider(Collider::solid_box([16.0, 0.5, 16.0]))
        .spawn();

    let player = Entity::box_mesh([0.0, 1.5, 0.0], [0.8, 1.2, 0.8])
        .material(Material::Textured(crate_tex))
        .cast_shadow(true)
        .collider(Collider::solid_box([0.8, 1.2, 0.8]))
        .spawn();

    let mut vy = 0.0_f32;
    let mut cam = FollowCamera::new(Vec3::new(0.0, 3.2, 6.5));

    while next_frame() {
        let p = pad(0);
        let [mx, my] = p.move_axis();
        vy -= 18.0 * dt();

        // Swept AABB movement (X -> Z -> Y) + trigger collection
        let hit = move_and_slide(player, Vec3::new(mx * 5.0 * dt(), vy * dt(), my * 5.0 * dt()));
        if hit.grounded {
            vy = if p.just_pressed(Btn::Cross) { 7.5 } else { 0.0 };
        }

        cam.update_ignoring(player.pos(), 0.0, 5.0, dt(), player);
        draw_scene();
    }
}
```

---

## 2. 3D Entities & Models API

| Function / Method | What it does | Example |
|---|---|---|
| `Entity::cube` / `box_mesh` / `plane` / `cylinder` / `sphere` | Fluent zero-alloc 3D builders | `Entity::sphere(pos, 0.5).tint(YELLOW).spawn()` |
| `.rot` / `.scale` / `.scale_xyz` / `.tint` / `.material` | Transform, color, and `Material` (`Solid`, `Textured`, `Emissive`, `Wireframe`) | `.material(Material::Emissive)` |
| `.cast_shadow(bool)` / `.collider(Collider)` / `.visible(bool)` | Shadows, AABB collider, and initial visibility | `.cast_shadow(true)` |
| `id.update(\|e\| ...)` / `id.pos()` / `id.despawn()` | Single-lock updates on an existing `EntityId` | `id.update(\|e\| { e.rot([0.0, y, 0.0]); })` |
| `draw_scene()` / `set_auto_sort_transparency(bool)` | Renders the 3D world (opaque → shadows → sorted translucent) | `draw_scene()` |
| `load_model("ship.obj")` / `draw_model(mesh, pos, rot, scale)` | Loads and draws cooked `.ps2mesh` models from `assets/` | `draw_model(ship, [0.0; 3], rot, 1.0)` |
| `SceneGraph::<N>` / `VuProgramBuilder::<N>` | Parent-child transform hierarchy and pure-Rust VU1 microcode | `graph.spawn_child(root, tr)` |

---

## 3. Lighting, Fog, Shadows & Cameras

| Function / Type | What it does | Example |
|---|---|---|
| `LightSlot::directional(dir, col, intensity)` | Directional light (supports `.with_specular(...)`) | `LightSlot::directional(d, WHITE, 1.0)` |
| `LightSlot::point(pos, col, intensity, range)` | Attenuated point light (`slot` `0..=3`) | `LightSlot::point(p, ORANGE, 1.0, 8.0)` |
| `set_light_system(LightSystem)` | Applies ambient + up to 4 lights atomically | `set_light_system(lights)` |
| `set_fog(color, near, far)` / `disable_fog()` | Hardware GS fog (`FOGCOL`) with zero CPU cost | `set_fog(rgb(10, 20, 35), 15.0, 60.0)` |
| `set_shadow_plane(y, opacity, ShadowMode)` | Planar ground shadows (`Alpha` or `Darken`) | `set_shadow_plane(0.0, 0.45, ShadowMode::Alpha)` |
| `set_camera(pos, target)` / `set_camera_orbit(t, yaw, pitch, dist)` | Look-at or orbital camera | `set_camera_orbit(center, yaw, 0.4, 7.0)` |
| `FollowCamera::new(offset)` | Spring-damped 3rd-person camera with raycast wall avoidance | `cam.update_ignoring(p, yaw, spd, dt(), id)` |
| `project_to_screen(pos) -> Option<(f32, f32, f32)>` | Projects 3D world position to 2D screen coordinates | HUD markers over 3D objects |

---

## 4. 3D AABB Physics & Pure `f32` Math

| Function / Type | What it does | Example |
|---|---|---|
| `Collider::solid_box(size)` / `Collider::trigger(size)` | Solid blocking AABB or non-blocking trigger volume | `Collider::trigger([0.6, 0.6, 0.6])` |
| `move_and_slide(id, delta) -> SlideResult` | Resolves `X → Z → Y` collisions (`grounded`, `hit_ceiling`, `hit_wall`, `triggers`) | `if res.triggers.contains(&Some(coin)) {}` |
| `raycast_world_ignoring(origin, dir, max, mask, ignore)` | Raycast returning `Option<RayHit>` (`entity`, `distance`, `point`, `normal`) | Line-of-sight / camera clipping |
| `Vec2` / `Vec3` / `Quat` / `Vec4` / `Mat4` / `Frustum` | 16-byte-aligned VU0/VU1 math types | `Vec3::new(1.0, 0.0, 0.0).normalize()` |
| `sqrt`, `rsqrt`, `sin`, `cos`, `tan`, `atan2`, `exp_neg` | Pure `f32` COP1 math (zero slow `f64` traps on R5900) | `let yaw = atan2(dz, dx);` |
| `lerp`, `lerp_angle`, `damp`, `analog_curve` | Frame-rate-independent smoothing and stick curves | `damp(v, target, 10.0, dt())` |
| `Rect` / `Rng32` | 2D layout splitting (`.inset`, `.split_top`, `.centered_in`) & deterministic PRNG | `rng.range_f32(-5.0, 5.0)` |

---

**Next →** **[Audio & Video](audio-and-video.md)** · **Prev ←** **[2D, Sprites & Text](2d-sprites-and-text.md)** · **[Docs Index](README.md)**
