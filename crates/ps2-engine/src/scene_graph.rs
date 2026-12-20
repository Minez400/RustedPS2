//! Hierarchical `SceneGraph` (parent/child nodes), `RenderObject`, `ShadowProjector`, and `VertexList`.

use ps2_formats::Rgba32;
use ps2_vu::math::{Mat4, Vec4};

use crate::mesh_loader::MeshHandle;
use crate::texture::TextureHandle;

#[derive(Clone, Copy, Debug)]
pub struct Transform3d {
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: [f32; 3],
}

impl Transform3d {
    pub const IDENTITY: Self = Self {
        position: [0.0; 3],
        rotation: [0.0; 3],
        scale: [1.0, 1.0, 1.0],
    };

    #[inline]
    pub const fn from_position(position: [f32; 3]) -> Self {
        Self {
            position,
            ..Self::IDENTITY
        }
    }

    #[inline]
    pub fn to_mat4(&self) -> Mat4 {
        Mat4::from_trs_euler(self.position, self.rotation, self.scale)
    }
}

impl Default for Transform3d {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// Bindable 3D mesh + material instance (`RenderObject`).
#[derive(Clone, Copy, Debug)]
pub struct RenderObject {
    pub mesh: MeshHandle,
    pub texture: Option<TextureHandle>,
    pub transform: Transform3d,
    pub tint: Rgba32,
    pub accurate_clipping: bool,
    pub backface_cull: bool,
    pub visible: bool,
}

#[inline]
const fn next_gen(g: u16) -> u16 {
    let n = g.wrapping_add(1);
    if n == 0 { 1 } else { n }
}

/// Generational handle to a node inside [`SceneGraph`] (rejects despawned/stale nodes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SceneNodeId {
    index: u16,
    generation: u16,
}

impl SceneNodeId {
    pub const INVALID: Self = Self {
        index: u16::MAX,
        generation: 0,
    };

    #[inline]
    pub const fn from_raw_parts(index: u16, generation: u16) -> Self {
        Self { index, generation }
    }

    #[inline]
    pub const fn index(self) -> usize {
        self.index as usize
    }

    #[inline]
    pub const fn generation(self) -> u16 {
        self.generation
    }

    #[inline]
    pub const fn is_valid(self) -> bool {
        self.index != u16::MAX && self.generation != 0
    }
}

#[derive(Clone, Copy)]
struct NodeSlot {
    active: bool,
    generation: u16,
    parent: Option<SceneNodeId>,
    local: Transform3d,
    world: Mat4,
    object: Option<RenderObject>,
}

impl NodeSlot {
    const EMPTY: Self = Self {
        active: false,
        generation: 1,
        parent: None,
        local: Transform3d::IDENTITY,
        world: Mat4::IDENTITY,
        object: None,
    };
}

/// Fixed-capacity hierarchical 3D scene graph propagating parent-to-child transforms cleanly.
pub struct SceneGraph<const MAX_NODES: usize> {
    slots: [NodeSlot; MAX_NODES],
}

impl<const MAX_NODES: usize> SceneGraph<MAX_NODES> {
    pub const fn new() -> Self {
        Self {
            slots: [NodeSlot::EMPTY; MAX_NODES],
        }
    }

    pub fn spawn_root(&mut self, local: Transform3d) -> Option<SceneNodeId> {
        self.spawn_node(None, local, None)
    }

    pub fn spawn_child(&mut self, parent: SceneNodeId, local: Transform3d) -> Option<SceneNodeId> {
        self.spawn_node(Some(parent), local, None)
    }

    pub fn spawn_node(
        &mut self,
        parent: Option<SceneNodeId>,
        local: Transform3d,
        object: Option<RenderObject>,
    ) -> Option<SceneNodeId> {
        if let Some(pid) = parent {
            if !self.is_alive(pid) {
                return None;
            }
        }
        let idx = self.slots.iter().position(|s| !s.active)?;
        let generation = self.slots[idx].generation;
        self.slots[idx] = NodeSlot {
            active: true,
            generation,
            parent,
            local,
            world: local.to_mat4(),
            object,
        };
        Some(SceneNodeId::from_raw_parts(idx as u16, generation))
    }

    #[inline]
    pub fn is_alive(&self, id: SceneNodeId) -> bool {
        self.slots
            .get(id.index())
            .is_some_and(|s| s.active && s.generation == id.generation())
    }

    /// Removes `id` from the scene graph, detaching any direct children into root nodes.
    pub fn despawn(&mut self, id: SceneNodeId) -> bool {
        if !self.is_alive(id) {
            return false;
        }
        let idx = id.index();
        self.slots[idx].active = false;
        self.slots[idx].parent = None;
        self.slots[idx].object = None;
        self.slots[idx].generation = next_gen(self.slots[idx].generation);
        for slot in &mut self.slots {
            if slot.active && slot.parent == Some(id) {
                slot.parent = None;
            }
        }
        true
    }

    /// Removes `id` and all of its descendant nodes in one non-recursive pass.
    pub fn despawn_subtree(&mut self, id: SceneNodeId) -> usize {
        if !self.is_alive(id) {
            return 0;
        }
        let mut mark = [false; MAX_NODES];
        mark[id.index()] = true;
        let mut changed = true;
        while changed {
            changed = false;
            for i in 0..MAX_NODES {
                if !mark[i] && self.slots[i].active {
                    if let Some(pid) = self.slots[i].parent {
                        if self.is_alive(pid) && mark[pid.index()] {
                            mark[i] = true;
                            changed = true;
                        }
                    }
                }
            }
        }
        let mut removed = 0usize;
        for (slot, &marked) in self.slots.iter_mut().zip(&mark) {
            if marked {
                slot.active = false;
                slot.parent = None;
                slot.object = None;
                slot.generation = next_gen(slot.generation);
                removed += 1;
            }
        }
        removed
    }

    /// Reparents `id` under `new_parent`, rejecting dead nodes or parent cycles.
    pub fn reparent(&mut self, id: SceneNodeId, new_parent: Option<SceneNodeId>) -> bool {
        if !self.is_alive(id) {
            return false;
        }
        if let Some(mut cur) = new_parent {
            if !self.is_alive(cur) {
                return false;
            }
            let mut steps = 0usize;
            while steps < MAX_NODES {
                if cur == id {
                    return false; // Reject cycle!
                }
                match self.slots[cur.index()].parent {
                    Some(next) if self.is_alive(next) => cur = next,
                    _ => break,
                }
                steps += 1;
            }
        }
        self.slots[id.index()].parent = new_parent;
        true
    }

    /// Clears all nodes and bumps active slot generations.
    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            if slot.active {
                slot.active = false;
                slot.parent = None;
                slot.object = None;
                slot.generation = next_gen(slot.generation);
            }
        }
    }

    pub fn set_local_transform(&mut self, id: SceneNodeId, local: Transform3d) {
        if self.is_alive(id) {
            self.slots[id.index()].local = local;
        }
    }

    pub fn world_matrix(&self, id: SceneNodeId) -> Option<Mat4> {
        self.is_alive(id).then(|| self.slots[id.index()].world)
    }

    pub fn object_mut(&mut self, id: SceneNodeId) -> Option<&mut Option<RenderObject>> {
        if self.is_alive(id) {
            Some(&mut self.slots[id.index()].object)
        } else {
            None
        }
    }

    /// Recomputes world matrices across the hierarchy (`O(N)` memoized pass, zero recursion).
    pub fn update_world_matrices(&mut self) {
        let mut local_mats = [Mat4::IDENTITY; MAX_NODES];
        let mut computed = [false; MAX_NODES];
        for (i, slot) in self.slots.iter().enumerate() {
            if slot.active {
                local_mats[i] = slot.local.to_mat4();
            }
        }
        let mut chain = [0usize; MAX_NODES];
        for start in 0..MAX_NODES {
            if !self.slots[start].active || computed[start] {
                continue;
            }
            let mut chain_len = 0usize;
            let mut cur = start;
            let mut base_world = Mat4::IDENTITY;
            while chain_len < MAX_NODES {
                chain[chain_len] = cur;
                chain_len += 1;
                match self.slots[cur].parent {
                    Some(pid) if self.is_alive(pid) => {
                        let p_idx = pid.index();
                        if computed[p_idx] {
                            base_world = self.slots[p_idx].world;
                            break;
                        }
                        if chain[..chain_len].contains(&p_idx) {
                            break; // Cycle guard
                        }
                        cur = p_idx;
                    }
                    _ => break,
                }
            }
            let mut acc = base_world;
            while chain_len > 0 {
                chain_len -= 1;
                let idx = chain[chain_len];
                acc = acc.mul_mat4(&local_mats[idx]);
                self.slots[idx].world = acc;
                computed[idx] = true;
            }
        }
    }
}

impl<const MAX_NODES: usize> Default for SceneGraph<MAX_NODES> {
    fn default() -> Self {
        Self::new()
    }
}

/// Planar / drop shadow decal projector projecting a biased shadow quad onto `ground_y`.
#[derive(Clone, Copy, Debug)]
pub struct ShadowProjector {
    pub caster_pos: [f32; 3],
    pub radius: f32,
    pub ground_y: f32,
    pub light_dir: [f32; 3],
    pub bias: f32,
    pub opacity: f32,
}

impl ShadowProjector {
    pub const fn new(
        caster_pos: [f32; 3],
        radius: f32,
        ground_y: f32,
        light_dir: [f32; 3],
    ) -> Self {
        Self {
            caster_pos,
            radius,
            ground_y,
            light_dir,
            bias: 0.01,
            opacity: 0.65,
        }
    }

    /// Projects `[BL, BR, TR, TL]` world quad onto `ground_y + bias` offset by `light_dir`.
    pub fn shadow_quad(&self) -> [Vec4; 4] {
        let dy = if self.light_dir[1].abs() > 0.05 {
            self.light_dir[1]
        } else {
            -1.0
        };
        let height = (self.caster_pos[1] - self.ground_y).max(0.0);
        // Preserve `dy` sign so shadows project away from the light under both toward-light (+Y)
        // and light-ray (-Y) conventions.
        let t = -height / dy;
        let cx = self.caster_pos[0] + self.light_dir[0] * t;
        let cz = self.caster_pos[2] + self.light_dir[2] * t;
        let y = self.ground_y + self.bias;
        let r = self.radius;
        [
            Vec4::point(cx - r, y, cz - r),
            Vec4::point(cx + r, y, cz - r),
            Vec4::point(cx + r, y, cz + r),
            Vec4::point(cx - r, y, cz + r),
        ]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ImmediateVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: Rgba32,
}

/// Error returned when a fixed-capacity [`VertexList`] is full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VertexListFull;

/// Immediate-mode procedural 3D vertex buffer (`VertexList`, `#![no_std]`).
pub struct VertexList<const MAX_VERTS: usize> {
    verts: [ImmediateVertex; MAX_VERTS],
    len: usize,
}

impl<const MAX_VERTS: usize> VertexList<MAX_VERTS> {
    const ZERO_VERT: ImmediateVertex = ImmediateVertex {
        pos: [0.0; 3],
        normal: [0.0, 1.0, 0.0],
        uv: [0.0; 2],
        color: Rgba32::WHITE,
    };

    pub const fn new() -> Self {
        Self {
            verts: [Self::ZERO_VERT; MAX_VERTS],
            len: 0,
        }
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn push_vertex(
        &mut self,
        pos: [f32; 3],
        normal: [f32; 3],
        uv: [f32; 2],
        color: Rgba32,
    ) -> Result<(), VertexListFull> {
        if self.len >= MAX_VERTS {
            return Err(VertexListFull);
        }
        self.verts[self.len] = ImmediateVertex {
            pos,
            normal,
            uv,
            color,
        };
        self.len += 1;
        Ok(())
    }

    #[inline]
    pub fn slice(&self) -> &[ImmediateVertex] {
        &self.verts[..self.len]
    }
}

impl<const MAX_NODES: usize> Default for VertexList<MAX_NODES> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_graph_despawn_cycle_rejection_and_generations() {
        let mut g: SceneGraph<8> = SceneGraph::new();
        let root = g.spawn_root(Transform3d::from_position([1.0, 0.0, 0.0])).unwrap();
        let child = g.spawn_child(root, Transform3d::from_position([2.0, 0.0, 0.0])).unwrap();
        let grand = g.spawn_child(child, Transform3d::from_position([3.0, 0.0, 0.0])).unwrap();

        // Reject cycles: root cannot become a child of its own descendant.
        assert!(!g.reparent(root, Some(grand)));
        assert!(!g.reparent(child, Some(child)));

        g.update_world_matrices();
        let wm = g.world_matrix(grand).unwrap();
        assert!((wm.cols[3].x - 6.0).abs() < 1e-4);

        // Despawning subtree removes child + grand and rejects stale handles.
        assert_eq!(g.despawn_subtree(child), 2);
        assert!(!g.is_alive(child));
        assert!(!g.is_alive(grand));
        assert!(g.spawn_child(child, Transform3d::IDENTITY).is_none());

        // Reusing freed slot bumps generation so old `child` stays dead.
        let fresh = g.spawn_root(Transform3d::IDENTITY).unwrap();
        assert_eq!(fresh.index(), child.index());
        assert_ne!(fresh.generation(), child.generation());
        assert!(!g.is_alive(child));
        assert!(g.is_alive(fresh));
    }
}
