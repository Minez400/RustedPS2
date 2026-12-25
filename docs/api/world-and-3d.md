# 3D World, Entities & VU1 (`ps2::render3d`)

`In prelude` (`use ps2::prelude::*;`) · Advanced: `use ps2::render3d::*;` · `use ps2::raw::vu::vu1_asm::*;`

Complete 3D engine running over the **EE → VIF1 → VU1 → GS** pipeline with a single-lock fluent `Entity` builder, zero-alloc geometric primitives, materials, cooked `.ps2mesh` models (from `.obj`/`.gltf`), hierarchical `SceneGraph`, and a VLIW assembler for custom VU1 microcode.

---

## When to Use

- Build full 3D PS2 games with cubes, boxes, planes, cylinders, spheres, and `.obj`/`.gltf` meshes.
- Update dozens of entities per frame with minimal lock overhead (`Entity` + `EntityExt::update`).
- Control materials (`Solid`, `Textured`, `Emissive`, `Wireframe`), depth-sorted transparency, and parent-child hierarchies (`SceneGraph`).
- Author custom VU1 microprograms in pure Rust with no external assembler (`VuProgramBuilder`).

---

## Example

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(resolution = "640x448p")]
fn main() {
    let tex = load_image("crate.png");

    // Spawn entities under a single lock with the fluent builder
    let _floor = Entity::plane([0.0, 0.0, 0.0], [16.0, 16.0])
        .tint(rgb(50, 70, 100))
        .collider(Collider::solid_box([16.0, 0.5, 16.0]))
        .spawn();

    let hero = Entity::cube([0.0, 1.0, 0.0], 0.6)
        .material(Material::Textured(tex))
        .cast_shadow(true)
        .spawn();

    set_camera([0.0, 4.0, 7.0], [0.0, 1.0, 0.0]);
    set_auto_sort_transparency(true);

    let mut angle = 0.0_f32;
    while next_frame() {
        angle += dt() * 1.4;
        hero.update(|e| {
            e.rot([0.0, angle, 0.0]);
        });
        draw_scene();
    }
}
```

---

## API Reference

### Fluent `Entity` Builder (single-lock)

All coordinate arguments accept `impl Into<[f32; 3]>` (`[x, y, z]` or `Vec3`).

| Function / Method | Description | Quick Example |
|---|---|---|
| `Entity::cube(pos, half_scale)` | Uniform cube centered at `pos` with half-extent `half_scale`. | `Entity::cube([0.0, 1.0, 0.0], 0.5).spawn()` |
| `Entity::box_mesh(pos, size)` | Box with full extents `[width, height, depth]`. | `Entity::box_mesh(p, [2.0, 0.5, 2.0]).spawn()` |
| `Entity::plane(pos, size_xz)` | Horizontal (`+Y`) plane with dimensions `[width_x, depth_z]`. | `Entity::plane([0.0, 0.0, 0.0], [12.0, 12.0])` |
| `Entity::cylinder(pos, radius, height)` | Zero-alloc vertical cylinder with normals and UVs. | `Entity::cylinder(p, 0.4, 2.0).spawn()` |
| `Entity::sphere(pos, radius)` | Zero-alloc UV sphere ready for Gouraud or textured shading. | `Entity::sphere(p, 0.5).tint(YELLOW).spawn()` |
| `Entity::primitive(pos, scale_xyz, kind)` | Any `PrimitiveKind` with explicit half-extents. | `Entity::primitive(p, [1.0; 3], PrimitiveKind::Cube)` |
| `.rot(rot)` / `.scale(s)` / `.scale_xyz(s)` | Euler rotation (radians) and uniform or per-axis scale. | `.rot([0.0, yaw, 0.0]).scale_xyz([1.0, 2.0, 1.0])` |
| `.tint(color)` / `.material(mat)` | Modulation color and `Material` (`Solid`, `Textured`, `Emissive`, `Wireframe`, `DefaultTile`). | `.tint(CYAN).material(Material::Emissive)` |
| `.tex_function(tf)` / `.cast_shadow(bool)` | Sets GS `TexFunction` and enables planar shadow projection. | `.cast_shadow(true)` |
| `.collider(col)` / `.layer(u8)` / `.visible(bool)` | Attaches AABB `Collider`, physics layer, and initial visibility. | `.collider(Collider::solid_box([1.0; 3]))` |
| `.spawn() -> EntityId` / `.try_spawn() -> Option<EntityId>` | Registers the entity in `World<128>` under one lock. | `let id = Entity::cube(p, 0.5).spawn();` |

### `EntityExt` (direct methods on `EntityId`)

| Method | Description | Quick Example |
|---|---|---|
| `id.update(\|e\| ...)` | Updates multiple fields (`pos`, `rot`, `scale`, `scale_xyz`, `tint`, `material`, `visible`, `cast_shadow`, `collider`) under one lock. | `id.update(\|e\| { e.pos(p).rot(r); });` |
| `id.pos() -> [f32; 3]` / `id.set_pos(p)` | Reads or updates the entity's 3D position. | `id.set_pos(Vec3::new(1.0, 0.0, 0.0));` |
| `id.set_rot(r)` / `id.set_scale(s)` / `id.set_scale_xyz(s)` | Updates Euler rotation and uniform/non-uniform scale. | `id.set_rot([0.0, yaw, 0.0]);` |
| `id.set_tint(c)` / `id.set_material(m)` / `id.set_visible(v)` | Updates tint, material, or visibility. | `id.set_visible(false);` |
| `id.is_alive() -> bool` / `id.despawn()` | Checks handle validity or removes the entity from the world. | `if id.is_alive() { id.despawn(); }` |

### World, Scene & `.obj` Models

| Function | Description | Quick Example |
|---|---|---|
| `draw_scene()` | Renders all visible 3D world entities (with cached model matrices). | `draw_scene();` |
| `set_auto_sort_transparency(bool)` | 3-pass rendering: Opaque (`ZMSK=0`) → Shadows (`ZMSK=1`) → Back-to-front translucent. | `set_auto_sort_transparency(true);` |
| `spawn_cube` / `spawn_colored_cube` / `spawn_box` / `spawn_plane` / `spawn_cylinder` / `spawn_sphere` / `spawn_primitive` | Functional spawn shortcuts (`try_spawn_*` variants also exist). | `let id = spawn_box(p, [2.0, 1.0, 2.0], WHITE);` |
| `despawn(id)` / `is_alive(id)` / `clear_world()` / `entity_count()` | Removes an entity, checks liveness, clears scene, or counts active entities. | `clear_world();` |
| `set_pos` / `move_by` / `get_pos` / `set_rot` / `rotate` / `get_rot` | Spatial transforms by `EntityId`. | `rotate(id, 0.0, dt(), 0.0);` |
| `set_scale` / `set_scale_xyz` / `get_scale_xyz` / `set_tint` / `set_material` / `set_tex_function` / `set_visible` | Updates scale, color, material, and visibility by `EntityId`. | `set_material(id, Material::Wireframe);` |
| `entities_overlap(a, b) -> bool` | Fast AABB overlap test between two entities. | `if entities_overlap(player, coin) { ... }` |
| `load_model("ship.obj") -> MeshHandle` (`try_load_model`) | Loads a `.ps2mesh` auto-cooked from `assets/` in `data.rpak`. | `let ship = load_model("ship.obj");` |
| `draw_model(mesh, pos, rot, scale)` | Immediately draws a `.ps2mesh` in the current frame. | `draw_model(ship, [0.0; 3], [0.0, y, 0.0], 1.0);` |

### `SceneGraph`, `Render3d` & `VuProgramBuilder`

| Type / Method | Description | Quick Example |
|---|---|---|
| `SceneGraph::<N>::new()` | Non-recursive parent → child graph (`spawn_root`, `spawn_child`, `set_local_transform`, `update_world_matrices`, `world_matrix`). | `let t = graph.spawn_child(root, tr)?;` |
| `VertexList::<N>` | Zero-alloc immediate `ImmediateVertex` buffer. | `let mut verts = VertexList::<128>::new();` |
| `Render3d::submit_vu1_batch(consts, verts, prim_bits)` | Submits a custom batch directly to the `vu1_shader3d` microprogram. | `Render3d::submit_vu1_batch(&c, &v, prim);` |
| `VuProgramBuilder::<N>` | 64-bit VLIW assembler (`push(upper::..., lower::...)`, `nop_e_nop`, `nop_nop`, `append_mpg_chain`). | `prog.push(upper::add(Dest::XYZW, Vf(3), Vf(1), Vf(2)), lower::nop());` |

---

> **See also:** [Lighting, Camera & Fog](lights-camera-fog.md) · [3D AABB Physics](physics.md) · [Math](math.md) · [API Index](README.md)
