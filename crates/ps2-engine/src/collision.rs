//! Zero-allocation 3D collision primitives (`Aabb`, `BoundingSphere`, `Ray`) and static flat `BvhTree`.

use ps2_vu::math::Vec4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Aabb {
    pub const EMPTY: Self = Self {
        min: [f32::INFINITY; 3],
        max: [f32::NEG_INFINITY; 3],
    };

    #[inline]
    pub const fn new(min: [f32; 3], max: [f32; 3]) -> Self {
        Self { min, max }
    }

    #[inline]
    pub fn from_center_radius(center: Vec4, radius: f32) -> Self {
        Self {
            min: [center.x - radius, center.y - radius, center.z - radius],
            max: [center.x + radius, center.y + radius, center.z + radius],
        }
    }

    #[inline]
    pub fn union(self, other: Self) -> Self {
        Self {
            min: [
                self.min[0].min(other.min[0]),
                self.min[1].min(other.min[1]),
                self.min[2].min(other.min[2]),
            ],
            max: [
                self.max[0].max(other.max[0]),
                self.max[1].max(other.max[1]),
                self.max[2].max(other.max[2]),
            ],
        }
    }

    #[inline]
    pub fn center(self) -> [f32; 3] {
        [
            0.5 * (self.min[0] + self.max[0]),
            0.5 * (self.min[1] + self.max[1]),
            0.5 * (self.min[2] + self.max[2]),
        ]
    }

    #[inline]
    pub fn intersects_aabb(self, other: Self) -> bool {
        self.min[0] <= other.max[0]
            && self.max[0] >= other.min[0]
            && self.min[1] <= other.max[1]
            && self.max[1] >= other.min[1]
            && self.min[2] <= other.max[2]
            && self.max[2] >= other.min[2]
    }

    #[inline]
    pub fn intersects_sphere(self, sphere: BoundingSphere) -> bool {
        if !sphere.radius.is_finite()
            || sphere.radius < 0.0
            || !sphere.center.x.is_finite()
            || !sphere.center.y.is_finite()
            || !sphere.center.z.is_finite()
            || !self.min[0].is_finite()
            || !self.min[1].is_finite()
            || !self.min[2].is_finite()
            || !self.max[0].is_finite()
            || !self.max[1].is_finite()
            || !self.max[2].is_finite()
            || self.min[0] > self.max[0]
            || self.min[1] > self.max[1]
            || self.min[2] > self.max[2]
        {
            return false;
        }
        let cx = sphere.center.x.clamp(self.min[0], self.max[0]);
        let cy = sphere.center.y.clamp(self.min[1], self.max[1]);
        let cz = sphere.center.z.clamp(self.min[2], self.max[2]);
        let dx = sphere.center.x - cx;
        let dy = sphere.center.y - cy;
        let dz = sphere.center.z - cz;
        (dx * dx + dy * dy + dz * dz) <= (sphere.radius * sphere.radius)
    }

    /// Slab ray-AABB test returning distance `t >= 0.0` if the ray intersects.
    pub fn intersect_ray(self, ray: Ray) -> Option<f32> {
        if ray.dir.dot3(ray.dir) <= 1e-12
            || self.min[0] > self.max[0]
            || self.min[1] > self.max[1]
            || self.min[2] > self.max[2]
        {
            return None;
        }
        let mut tmin = 0.0f32;
        let mut tmax = f32::INFINITY;
        let origins = [ray.origin.x, ray.origin.y, ray.origin.z];
        let dirs = [ray.dir.x, ray.dir.y, ray.dir.z];

        let mut axis = 0;
        while axis < 3 {
            let d = dirs[axis];
            let abs_d = if d < 0.0 { -d } else { d };
            if abs_d < 1e-8 {
                if origins[axis] < self.min[axis] || origins[axis] > self.max[axis] {
                    return None;
                }
            } else {
                let inv = 1.0 / d;
                let mut t1 = (self.min[axis] - origins[axis]) * inv;
                let mut t2 = (self.max[axis] - origins[axis]) * inv;
                if t1 > t2 {
                    core::mem::swap(&mut t1, &mut t2);
                }
                if t1 > tmin {
                    tmin = t1;
                }
                if t2 < tmax {
                    tmax = t2;
                }
                if tmin > tmax {
                    return None;
                }
            }
            axis += 1;
        }
        Some(tmin)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundingSphere {
    pub center: Vec4,
    pub radius: f32,
}

impl BoundingSphere {
    #[inline]
    pub const fn new(center: Vec4, radius: f32) -> Self {
        Self { center, radius }
    }

    #[inline]
    pub fn intersects(self, other: Self) -> bool {
        if self.radius < 0.0 || other.radius < 0.0 {
            return false;
        }
        let d = self.center.sub3(other.center);
        let r = self.radius + other.radius;
        d.dot3(d) <= r * r
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: Vec4,
    pub dir: Vec4,
}

impl Ray {
    #[inline]
    pub fn new(origin: Vec4, dir: Vec4) -> Self {
        Self {
            origin,
            dir: dir.normalize3(),
        }
    }
}

/// Leaf or internal node inside a flat, cache-friendly `BvhTree`.
#[derive(Clone, Copy, Debug)]
pub struct BvhNode {
    pub bounds: Aabb,
    pub left: u16,
    pub right: u16,
    pub payload_id: u32,
    pub is_leaf: bool,
}

impl Default for BvhNode {
    fn default() -> Self {
        Self {
            bounds: Aabb::EMPTY,
            left: 0,
            right: 0,
            payload_id: 0,
            is_leaf: true,
        }
    }
}

/// Static-capacity zero-allocation BVH supporting sphere and ray broad-phase queries.
pub struct BvhTree<const MAX_NODES: usize> {
    nodes: [BvhNode; MAX_NODES],
    node_count: usize,
    root: Option<u16>,
}

impl<const MAX_NODES: usize> BvhTree<MAX_NODES> {
    pub const fn new() -> Self {
        Self {
            nodes: [BvhNode {
                bounds: Aabb::EMPTY,
                left: 0,
                right: 0,
                payload_id: 0,
                is_leaf: true,
            }; MAX_NODES],
            node_count: 0,
            root: None,
        }
    }

    pub fn clear(&mut self) {
        self.node_count = 0;
        self.root = None;
    }

    /// Rebuilds a balanced top-down BVH over `(payload_id, Aabb)` items in place (zero heap alloc).
    /// Caps input to `(MAX_NODES + 1) / 2` leaves so node capacity is never exhausted mid-build.
    pub fn rebuild(&mut self, items: &mut [(u32, Aabb)]) {
        self.clear();
        if items.is_empty() || MAX_NODES == 0 {
            return;
        }
        let max_leaves = MAX_NODES.div_ceil(2);
        let usable = items.len().min(max_leaves);
        self.root = self.build_recursive(&mut items[..usable], 0);
    }

    fn build_recursive(&mut self, items: &mut [(u32, Aabb)], depth: usize) -> Option<u16> {
        if items.is_empty() || self.node_count >= MAX_NODES {
            return None;
        }
        let node_idx = self.node_count;
        self.node_count += 1;

        if items.len() == 1 {
            self.nodes[node_idx] = BvhNode {
                bounds: items[0].1,
                left: 0,
                right: 0,
                payload_id: items[0].0,
                is_leaf: true,
            };
            return Some(node_idx as u16);
        }

        let mut total = Aabb::EMPTY;
        for &(_, b) in items.iter() {
            total = total.union(b);
        }

        // Partition along the longest axis around the midpoint. Once depth exceeds 24,
        // force balanced median splits so tree height is strictly < 64 (traversal stack size).
        let mid = if depth >= 24 {
            items.len() / 2
        } else {
            let extents = [
                total.max[0] - total.min[0],
                total.max[1] - total.min[1],
                total.max[2] - total.min[2],
            ];
            let axis = if extents[0] >= extents[1] && extents[0] >= extents[2] {
                0
            } else if extents[1] >= extents[2] {
                1
            } else {
                2
            };
            let split = 0.5 * (total.min[axis] + total.max[axis]);

            let mut m = 0usize;
            let mut i = 0usize;
            while i < items.len() {
                if items[i].1.center()[axis] < split {
                    items.swap(i, m);
                    m += 1;
                }
                i += 1;
            }
            if m == 0 || m == items.len() {
                items.len() / 2
            } else {
                m
            }
        };

        let (left_slice, right_slice) = items.split_at_mut(mid);
        let left = self.build_recursive(left_slice, depth + 1)?;
        let right = self.build_recursive(right_slice, depth + 1)?;
        self.nodes[node_idx] = BvhNode {
            bounds: total,
            left,
            right,
            payload_id: 0,
            is_leaf: false,
        };
        Some(node_idx as u16)
    }

    /// Queries all payload IDs whose bounding boxes overlap `sphere`, writing hits into `out`.
    pub fn query_sphere(&self, sphere: BoundingSphere, out: &mut [u32]) -> usize {
        let Some(root) = self.root else {
            return 0;
        };
        let mut stack = [0u16; 64];
        let mut sp = 0usize;
        stack[sp] = root;
        sp += 1;

        let mut hits = 0usize;
        while sp > 0 && hits < out.len() {
            sp -= 1;
            let node = self.nodes[stack[sp] as usize];
            if !node.bounds.intersects_sphere(sphere) {
                continue;
            }
            if node.is_leaf {
                out[hits] = node.payload_id;
                hits += 1;
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.left;
                stack[sp + 1] = node.right;
                sp += 2;
            }
        }
        hits
    }

    /// Casts a ray through the BVH and returns the closest hit `(payload_id, distance)`.
    pub fn raycast(&self, ray: Ray) -> Option<(u32, f32)> {
        let root = self.root?;
        let mut stack = [0u16; 64];
        let mut sp = 0usize;
        stack[sp] = root;
        sp += 1;

        let mut best: Option<(u32, f32)> = None;
        while sp > 0 {
            sp -= 1;
            let node = self.nodes[stack[sp] as usize];
            let Some(t) = node.bounds.intersect_ray(ray) else {
                continue;
            };
            if let Some((_, best_t)) = best {
                if t >= best_t {
                    continue;
                }
            }
            if node.is_leaf {
                best = Some((node.payload_id, t));
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.left;
                stack[sp + 1] = node.right;
                sp += 2;
            }
        }
        best
    }
}

impl<const MAX_NODES: usize> Default for BvhTree<MAX_NODES> {
    fn default() -> Self {
        Self::new()
    }
}
