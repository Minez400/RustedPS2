# Lighting, Camera, Fog & Shadows (`ps2::render3d`)

`In prelude` (`use ps2::prelude::*;`) · Advanced controls: `use ps2::render3d::{Render3d, Camera, CameraCtrl, ShadowProjector};`

4 simultaneous lights (directional and point lights with distance attenuation and Blinn-Phong specular highlights), hardware GS fog (`FOGCOL`), planar projected shadows, orbital camera, third-person `FollowCamera` with raycast wall avoidance, and 3D→2D screen projection.

---

## When to Use

- Configure up to 4 light sources (sun + torches/lamps) with real-time specular highlights.
- Enable native GS atmospheric fog with zero CPU overhead (`set_fog`).
- Project planar ground shadows (`set_shadow_plane` + `.cast_shadow(true)`).
- Build an orbital inspection camera or smooth third-person `FollowCamera`.
- Project 3D coordinates to screen space (`project_to_screen`) for health bars and HUD markers.

---

## Example

```rust
use ps2::prelude::*;

// 1. 4-light system applied under a single lock
let lights = LightSystem::new([0.14, 0.16, 0.22])
    .with_light(
        0,
        LightSlot::directional([0.4, 0.8, 0.3], rgb(255, 244, 220), 1.0)
            .with_specular_rgb([0.35, 0.35, 0.35], 24.0),
    )
    .with_light(
        1,
        LightSlot::point([2.0, 1.5, 0.0], rgb(255, 140, 40), 1.0, 8.0)
            .with_specular(rgb(255, 180, 80), 0.6, 32.0),
    );
set_light_system(lights);

// 2. Hardware fog + planar shadows on ground plane Y = 0
set_fog(rgb(12, 22, 38), 18.0, 65.0);
set_shadow_plane(0.0, 0.45, ShadowMode::Alpha);

// 3. Smoothed third-person camera with wall avoidance
let mut cam = FollowCamera::new(Vec3::new(0.0, 3.2, 6.5));
cam.update_ignoring(player_pos, player_yaw, player_speed, dt(), player_id);

// 4. HUD marker above a 3D enemy
if let Some((sx, sy, _z)) = project_to_screen(enemy_pos) {
    text!(sx - 20.0, sy - 16.0, YELLOW, "BOSS");
}
```

---

## API Reference

### Lighting (`LightSystem` & `LightSlot`)

| Function / Method | Description | Quick Example |
|---|---|---|
| `set_ambient_light(r, g, b)` | Sets global ambient light color in `0.0..=1.0`. | `set_ambient_light(0.18, 0.20, 0.26);` |
| `set_directional_light(slot, dir, color, intensity)` | Configures a directional light in slot `0..=3`. | `set_directional_light(0, [0.4, 0.8, 0.3], WHITE, 1.0);` |
| `set_point_light(slot, pos, color, intensity, range)` | Configures an attenuated point light in slot `0..=3`. | `set_point_light(1, p, ORANGE, 1.0, 10.0);` |
| `disable_light(slot)` | Disables light slot `0..=3`. | `disable_light(2);` |
| `LightSlot::directional(dir, color, intensity)` | Builds a directional slot (supports `.with_specular(...)` and `.with_specular_rgb(...)`). | `LightSlot::directional(d, WHITE, 1.0)` |
| `LightSlot::point(pos, color, intensity, range)` | Builds a point light slot with range and optional specular. | `LightSlot::point(p, CYAN, 1.0, 8.0)` |
| `LightSlot::disabled()` | Explicitly disabled light slot. | `set_light_slot(3, LightSlot::disabled());` |
| `LightSystem::new(ambient).with_light(slot, ls)` | Bundles ambient + up to 4 lights for atomic updates. | `set_light_system(sys);` |
| `set_light_slot(slot, ls)` / `set_light_system(sys)` | Applies a single slot or full system under one lock. | `set_light_system(lights);` |

### GS Fog & Planar Shadows

| Function / Method | Description | Quick Example |
|---|---|---|
| `set_fog(color, near, far)` | Enables hardware GS fog (`FOGCOL` + `XYZF2` + `PRIM.FGE`). | `set_fog(rgb(10, 20, 35), 15.0, 60.0);` |
| `set_fog_config(FogConfig)` / `disable_fog()` | Applies a full `FogConfig` or disables fog. | `disable_fog();` |
| `set_shadow_plane(ground_y, opacity, mode)` | Enables planar shadows (`ShadowMode::Alpha` or `ShadowMode::Darken`). | `set_shadow_plane(0.0, 0.4, ShadowMode::Alpha);` |
| `set_shadow_light_dir(dir)` / `set_shadows(cfg)` / `disable_shadows()` | Adjusts shadow direction, applies `ShadowPlaneConfig`, or disables shadows. | `set_shadow_light_dir([0.3, -1.0, 0.2]);` |
| `ShadowProjector::new(pos, radius, ground_y, light_dir)` | Computes a planar shadow quad manually (`shadow_quad() -> [Vec4; 4]`). | `let q = shadow.shadow_quad();` |

### Camera, `FollowCamera` & 3D→2D Projection

| Function / Method | Description | Quick Example |
|---|---|---|
| `set_camera(pos, target)` | Places camera looking at `target`. | `set_camera([0.0, 3.0, 6.0], [0.0, 1.0, 0.0]);` |
| `set_camera_orbit(target, yaw, pitch, dist)` | Orbital camera powered by fast COP1 `sin`/`cos`. | `set_camera_orbit(center, yaw, 0.4, 8.0);` |
| `set_camera_fov(deg)` / `camera_pos()` | Sets vertical FOV in degrees or returns current camera position. | `set_camera_fov(65.0);` |
| `FollowCamera::new(offset)` | Spring-damped 3rd-person camera with dynamic FOV and wall avoidance (`update`, `update_ignoring`). | `cam.update_ignoring(p, yaw, spd, dt(), player);` |
| `project_to_screen(pos) -> Option<(f32, f32, f32)>` | Projects 3D world position to screen `(x, y, z)` (`None` if behind camera). | `if let Some((x, y, _)) = project_to_screen(p) {}` |
| `Render3d::set_view(fov_deg, near, far)` | Sets FOV and `near`/`far` clip planes. | `Render3d::set_view(60.0, 0.1, 200.0);` |
| `Render3d::orbit_camera` / `turn_camera` / `pan_camera` / `dolly_camera` | Advanced camera controls (orbit, FPS look, pan, zoom). | `Render3d::turn_camera(dyaw, dpitch);` |

---

> **See also:** [3D World & Entities](world-and-3d.md) · [2D Drawing & Billboards](draw-2d.md) · [3D Physics](physics.md) · [API Index](README.md)
