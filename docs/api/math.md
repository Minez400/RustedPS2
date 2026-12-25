# Math & Geometry (`ps2::math`)

`In prelude` (`use ps2::prelude::*;`) · Also available via `use ps2::math::*;`

16-byte-aligned vector, quaternion, and matrix types (VU0/VU1), UI layout rects, fast PRNG, and **pure `f32`** trigonometry — never silently promoting to `f64`, avoiding slow software-float traps on the Emotion Engine (MIPS R5900).

---

## When to Use

- Any 2D/3D position, direction, rotation, interpolation, or camera calculation.
- Frame-rate-independent smoothing (`damp`, `lerp`, `lerp_angle`) and analog stick curves (`analog_curve`).
- Zero-math HUD/menu splitting (`Rect::split_*`, `inset`, `centered_in`).
- Deterministic random numbers without `std` (`Rng32`).

---

## Example

```rust
use ps2::prelude::*;

// Frame-rate-independent smoothing
let target = Vec3::new(4.0, 1.0, -2.0);
let pos = Vec3::new(0.0, 1.0, 0.0).lerp(target, 1.0 - exp_neg(8.0 * dt()));

// Exponential response curve with radial deadzone for DualShock 2 analog sticks
let stick = Vec2::new(pad(0).stick_x(), pad(0).stick_y());
let curved = analog_curve(stick, 0.18, 2.0);

// HUD layout without manual pixel math
let screen = Rect::new(0.0, 0.0, 640.0, 448.0).inset(16.0);
let (top_bar, body) = screen.split_top(48.0);
let modal = Rect::new(0.0, 0.0, 320.0, 180.0).centered_in(body);

// Deterministic PRNG
let mut rng = Rng32::new(0x1337_CAFE);
let spawn_x = rng.range_f32(-6.0, 6.0);
```

---

## API Reference

### Vectors, Quaternions, Matrices & Frustum

| Type | Constants & Fields | Key Methods |
|---|---|---|
| `Vec2` | `x, y`, `ZERO`, `ONE`, `X`, `Y` | `+`, `-`, `* f32`, `f32 * v`, `/`, `dot`, `length`, `length_sq`, `normalize`, `lerp`, `From<[f32; 2]>` |
| `Vec3` | `x, y, z`, `ZERO`, `ONE`, `X`, `Y`, `Z` | `+`, `-`, `* f32`, `f32 * v`, `/`, `dot`, `cross`, `distance`, `length`, `normalize`, `lerp`, `From<[f32; 3]>` |
| `Quat` | `w, x, y, z`, `IDENTITY` | `from_axis_angle`, `from_euler`, `to_mat4`, `conjugate`, `normalize`, `rotate_vec3`, `rotate_vec4`, `nlerp`, `q1 * q2` |
| `Vec4` | 16-byte aligned (VU0/VU1) | 4D homogeneous ops (`x, y, z, w`), multiplication with `Mat4`. |
| `Mat4` | 16-byte aligned (VU0/VU1) | `IDENTITY`, `from_trs_euler`, `mul_mat4`, `mul_vec4`, `transform_normal3`. |
| `Frustum` | 6 clip planes | `Frustum::from_mvp(mvp)` and sphere/AABB visibility culling. |

### Fast COP1 Functions (`f32`)

| Function | Description | Quick Example |
|---|---|---|
| `sqrt(x)` / `rsqrt(x)` | Square root and inverse `1 / sqrt(x)` guarded against subnormals and `NaN`. | `let inv = rsqrt(len_sq);` |
| `sin(rad)` / `cos(rad)` / `tan(rad)` / `atan2(y, x)` | Pure `f32` trigonometry with no `libm` dependency. | `let yaw = atan2(dz, dx);` |
| `abs(x)` / `exp_neg(x)` | Absolute value and fast $e^{-x}$ for exponential decay. | `let k = exp_neg(6.0 * dt());` |
| `lerp(a, b, t)` / `lerp_angle(a, b, t)` | Linear and shortest-arc angular interpolation in $O(1)$. | `let a = lerp_angle(cur, dst, 0.15);` |
| `damp(current, target, lambda, dt)` | Frame-rate-independent damping (`1 - exp(-lambda * dt)`). | `let v = damp(v, target, 10.0, dt());` |
| `analog_curve(stick, deadzone, exponent)` | Radial deadzone + exponential curve (`1.0..=3.0`) for analog sticks. | `let mv = analog_curve(s, 0.15, 2.0);` |

### `Rect` (2D/HUD Layout) & `Rng32` (PRNG)

| Function / Method | Description | Quick Example |
|---|---|---|
| `Rect::new(x, y, w, h)` | Creates a 2D layout / hit-test rectangle. | `let r = Rect::new(0.0, 0.0, 640.0, 448.0);` |
| `.inset(pad)` / `.centered_in(parent)` | Shrinks by padding or centers inside a parent `Rect`. | `box_r.centered_in(screen)` |
| `.split_top(h)` / `.split_bottom(h)` / `.split_left(w)` / `.split_right(w)` | Splits a rectangle into two non-overlapping slices. | `let (hdr, rest) = screen.split_top(40.0);` |
| `.contains(px, py)` / `.intersects(other)` | Point-in-rect and rect-rect overlap checks. | `if btn.contains(mx, my) { ... }` |
| `Rng32::new(seed)` | Zero-alloc deterministic XorShift32 generator. | `let mut rng = Rng32::new(42);` |
| `rng.next_u32()` / `rng.next_f32()` / `rng.range_i32(lo, hi)` / `rng.range_f32(lo, hi)` | Generates integers, floats in `[0, 1)`, or ranged values. | `let n = rng.range_i32(0, 10);` |

> **Tip:** All 3D facade functions (`Entity::*`, `set_pos`, `set_camera`, `move_and_slide`, `raycast_world`, `FollowCamera::update`) accept both `[f32; 3]` and `Vec3`.

---

> **See also:** [3D World](world-and-3d.md) · [3D Physics](physics.md) · [2D Drawing](draw-2d.md) · [API Index](README.md)
