//! Zero-allocation 3D AABB physics (`Collider`, axis-separated `move_and_slide`, `raycast_world`).

use ps2_vu::math::Vec4;
use ps2_vu::trig::abs_f32;

use crate::collision::Aabb;
use crate::ecs::{EntityId, World};

const SKIN_EPS: f32 = 1e-4;

/// Collision volume attached to an entity in [`World`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Collider {
    #[default]
    None,
    Solid { half_extents: [f32; 3] },
    Trigger { half_extents: [f32; 3] },
}

impl Collider {
    #[inline]
    pub const fn solid(half_extents: [f32; 3]) -> Self {
        Self::Solid { half_extents }
    }

    /// Creates a solid AABB from total box dimensions `[width, height, depth]`.
    #[inline]
    pub const fn solid_box(size: [f32; 3]) -> Self {
        Self::Solid {
            half_extents: [size[0] * 0.5, size[1] * 0.5, size[2] * 0.5],
        }
    }

    #[inline]
    pub const fn trigger(half_extents: [f32; 3]) -> Self {
        Self::Trigger { half_extents }
    }

    /// Creates a trigger AABB from total box dimensions `[width, height, depth]`.
    #[inline]
    pub const fn trigger_box(size: [f32; 3]) -> Self {
        Self::Trigger {
            half_extents: [size[0] * 0.5, size[1] * 0.5, size[2] * 0.5],
        }
    }

    #[inline]
    pub const fn half_extents(self) -> Option<[f32; 3]> {
        match self {
            Self::None => None,
            Self::Solid { half_extents } | Self::Trigger { half_extents } => Some(half_extents),
        }
    }

    #[inline]
    pub const fn is_solid(self) -> bool {
        matches!(self, Self::Solid { .. })
    }

    #[inline]
    pub const fn is_trigger(self) -> bool {
        matches!(self, Self::Trigger { .. })
    }

    #[inline]
    pub fn world_aabb(self, pos: [f32; 3]) -> Option<Aabb> {
        let h = self.half_extents()?;
        let hx = abs_f32(h[0]);
        let hy = abs_f32(h[1]);
        let hz = abs_f32(h[2]);
        Some(Aabb::new(
            [pos[0] - hx, pos[1] - hy, pos[2] - hz],
            [pos[0] + hx, pos[1] + hy, pos[2] + hz],
        ))
    }
}

/// Outcome of axis-separated [`move_and_slide`] collision resolution.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SlideResult {
    pub pos: [f32; 3],
    pub hit_x: bool,
    pub hit_y: bool,
    pub hit_z: bool,
    pub grounded: bool,
    pub ceiling: bool,
    pub triggers: [Option<EntityId>; 4],
}

/// Nearest intersection returned by [`raycast_world`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    pub entity: EntityId,
    pub distance: f32,
    pub point: [f32; 3],
    pub normal: [f32; 3],
}

fn resolve_axis<const MAX: usize>(
    world: &World<MAX>,
    mover: EntityId,
    pos: &mut [f32; 3],
    half: [f32; 3],
    axis: usize,
    delta: f32,
) -> bool {
    if !delta.is_finite() || delta == 0.0 {
        return false;
    }
    let start = pos[axis];
    let target = start + delta;
    let sweep_min_axis = start.min(target) - half[axis];
    let sweep_max_axis = start.max(target) + half[axis];

    let mut sweep_min = [pos[0] - half[0], pos[1] - half[1], pos[2] - half[2]];
    let mut sweep_max = [pos[0] + half[0], pos[1] + half[1], pos[2] + half[2]];
    sweep_min[axis] = sweep_min_axis;
    sweep_max[axis] = sweep_max_axis;
    let sweep_box = Aabb::new(sweep_min, sweep_max);

    let mut resolved = target;
    let mut hit = false;

    world.for_each_collider(|other, other_pos, col| {
        if other == mover || !col.is_solid() || !world.entities_collide_layers(mover, other) {
            return;
        }
        let Some(b) = col.world_aabb(other_pos) else {
            return;
        };
        if !sweep_box.intersects_aabb(b) {
            return;
        }
        // Require strict overlap on perpendicular axes so resting flush on a floor/wall never snags sliding.
        let mut p = 0;
        while p < 3 {
            if p != axis
                && (sweep_min[p] >= b.max[p] - SKIN_EPS * 0.5
                    || sweep_max[p] <= b.min[p] + SKIN_EPS * 0.5)
            {
                return;
            }
            p += 1;
        }
        let b_center = (b.min[axis] + b.max[axis]) * 0.5;
        if delta > 0.0 {
            let stop = b.min[axis] - half[axis] - SKIN_EPS;
            if stop < resolved
                && (b.min[axis] >= start + half[axis] - SKIN_EPS * 2.0 || b_center > start)
            {
                resolved = stop.max(start);
                hit = true;
            }
        } else {
            let stop = b.max[axis] + half[axis] + SKIN_EPS;
            if stop > resolved
                && (b.max[axis] <= start - half[axis] + SKIN_EPS * 2.0 || b_center < start)
            {
                resolved = stop.min(start);
                hit = true;
            }
        }
    });

    pos[axis] = resolved;
    hit
}

/// Moves `id` by `delta` with axis-separated solid AABB resolution (`X -> Z -> Y`) and trigger collection.
pub fn move_and_slide<const MAX: usize>(
    world: &mut World<MAX>,
    id: EntityId,
    delta: [f32; 3],
) -> SlideResult {
    let Some(start) = world.position(id) else {
        return SlideResult::default();
    };
    let mut pos = [start.x, start.y, start.z];
    let col = world.collider(id);
    let Some(raw_half) = col.half_extents() else {
        pos[0] += delta[0];
        pos[1] += delta[1];
        pos[2] += delta[2];
        world.set_position(id, Vec4::point(pos[0], pos[1], pos[2]));
        return SlideResult {
            pos,
            ..SlideResult::default()
        };
    };
    let half = [abs_f32(raw_half[0]), abs_f32(raw_half[1]), abs_f32(raw_half[2])];

    let start_pos = pos;
    let hit_x = resolve_axis(world, id, &mut pos, half, 0, delta[0]);
    let hit_z = resolve_axis(world, id, &mut pos, half, 2, delta[2]);
    let hit_y = resolve_axis(world, id, &mut pos, half, 1, delta[1]);

    world.set_position(id, Vec4::point(pos[0], pos[1], pos[2]));

    // Sweep AABB covers start..=end so fast movers cannot tunnel over thin triggers.
    let sweep_box = Aabb::new(
        [
            start_pos[0].min(pos[0]) - half[0],
            start_pos[1].min(pos[1]) - half[1],
            start_pos[2].min(pos[2]) - half[2],
        ],
        [
            start_pos[0].max(pos[0]) + half[0],
            start_pos[1].max(pos[1]) + half[1],
            start_pos[2].max(pos[2]) + half[2],
        ],
    );
    let mut triggers = [None; 4];
    let mut trig_n = 0usize;
    world.for_each_collider(|other, other_pos, other_col| {
        if trig_n >= triggers.len()
            || other == id
            || !other_col.is_trigger()
            || !world.entities_collide_layers(id, other)
        {
            return;
        }
        if let Some(tb) = other_col.world_aabb(other_pos) {
            if sweep_box.intersects_aabb(tb) {
                triggers[trig_n] = Some(other);
                trig_n += 1;
            }
        }
    });

    SlideResult {
        pos,
        hit_x,
        hit_y,
        hit_z,
        grounded: hit_y && delta[1] < 0.0,
        ceiling: hit_y && delta[1] > 0.0,
        triggers,
    }
}

/// Exact slab ray-AABB intersection returning `(t, hit_normal)` — works even for zero-thickness planes.
fn intersect_ray_aabb_with_normal(
    origin: [f32; 3],
    dir: [f32; 3],
    aabb: Aabb,
) -> Option<(f32, [f32; 3])> {
    let mut tmin = 0.0f32;
    let mut tmax = f32::INFINITY;
    let mut hit_normal = [0.0f32; 3];
    let mut hit_any_slab = false;

    for axis in 0..3 {
        let d = dir[axis];
        if abs_f32(d) < 1e-8 {
            if origin[axis] < aabb.min[axis] || origin[axis] > aabb.max[axis] {
                return None;
            }
            continue;
        }
        let inv_d = 1.0 / d;
        let mut t1 = (aabb.min[axis] - origin[axis]) * inv_d;
        let mut t2 = (aabb.max[axis] - origin[axis]) * inv_d;
        let mut n_sign = -1.0f32;
        if d < 0.0 {
            core::mem::swap(&mut t1, &mut t2);
            n_sign = 1.0;
        }
        if t1 > tmin || (!hit_any_slab && t1 >= tmin) {
            tmin = t1;
            hit_normal = [0.0; 3];
            hit_normal[axis] = n_sign;
            hit_any_slab = true;
        }
        if t2 < tmax {
            tmax = t2;
        }
        if tmin > tmax {
            return None;
        }
    }
    if !hit_any_slab {
        // Ray starts strictly inside the AABB: return outward normal opposing ray direction.
        hit_normal = [-dir[0], -dir[1], -dir[2]];
    }
    Some((tmin, hit_normal))
}

/// Casts a ray against all `Collider::Solid` entities in `world` whose layer bit is set in `layer_mask`.
pub fn raycast_world<const MAX: usize>(
    world: &World<MAX>,
    origin: [f32; 3],
    dir: [f32; 3],
    max_dist: f32,
    layer_mask: u8,
    ignore: Option<EntityId>,
) -> Option<RayHit> {
    if !max_dist.is_finite()
        || max_dist <= 0.0
        || !origin[0].is_finite()
        || !origin[1].is_finite()
        || !origin[2].is_finite()
        || !dir[0].is_finite()
        || !dir[1].is_finite()
        || !dir[2].is_finite()
    {
        return None;
    }
    let d_raw = Vec4::dir(dir[0], dir[1], dir[2]);
    let d2 = d_raw.dot3(d_raw);
    if !d2.is_finite() || d2 <= 1e-12 {
        return None;
    }
    let d = d_raw.normalize3();
    let d_arr = [d.x, d.y, d.z];

    let mut best: Option<RayHit> = None;
    let mut best_t = max_dist;

    world.for_each_collider(|entity, pos, col| {
        if ignore == Some(entity) || !col.is_solid() {
            return;
        }
        let layer = world.entity_layer(entity).unwrap_or(0);
        if (layer_mask & (1u8 << (layer & 7))) == 0 {
            return;
        }
        let Some(aabb) = col.world_aabb(pos) else {
            return;
        };
        if let Some((t, normal)) = intersect_ray_aabb_with_normal(origin, d_arr, aabb) {
            if t >= 0.0 && t <= best_t {
                best_t = t;
                let pt = [origin[0] + d.x * t, origin[1] + d.y * t, origin[2] + d.z * t];
                best = Some(RayHit {
                    entity,
                    distance: t,
                    point: pt,
                    normal,
                });
            }
        }
    });
    best
}
