//! Cache-friendly SoA (Structure-of-Arrays) fixed-capacity ECS `World` with generational IDs.

use ps2_formats::Rgba32;
use ps2_gs::tex_regs::TexFunction;
use ps2_vu::math::{Mat4, Vec4};

use crate::collision::{Aabb, BoundingSphere};
use crate::light::LightRig;
use crate::lights_ext::{LightSlot, LightSystem, LightType};
use crate::material::{FogConfig, Material, ShadowPlaneConfig};
use crate::physics::Collider;
use crate::primitives3d::PrimitiveKind;

/// Generational handle preventing dangling entity references across scene edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityId {
    pub index: u16,
    pub generation: u16,
}

impl EntityId {
    /// Sentinel handle guaranteed never to refer to a live entity.
    pub const INVALID: Self = Self {
        index: u16::MAX,
        generation: 0,
    };

    #[inline]
    pub const fn is_valid(self) -> bool {
        self.index != u16::MAX
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshComponent {
    pub mesh_hash: u64,
    pub tex_hash: u64,
    pub tint: Rgba32,
    pub visible: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneError {
    WorldFull,
}

/// Zero-allocation Structure-of-Arrays scene world aligned for R5900 cache lines & VU0 math.
pub struct World<const MAX: usize> {
    active: [bool; MAX],
    generations: [u16; MAX],
    positions: [Vec4; MAX],
    rotations: [Vec4; MAX],
    scales: [[f32; 3]; MAX],
    cached_models: [Mat4; MAX],
    dirty_models: [bool; MAX],
    radii: [f32; MAX],
    meshes: [Option<MeshComponent>; MAX],
    materials: [Material; MAX],
    tex_functions: [TexFunction; MAX],
    primitives: [PrimitiveKind; MAX],
    cast_shadows: [bool; MAX],
    colliders: [Collider; MAX],
    layers: [u8; MAX],
    collision_masks: [u8; MAX],
    layer_visibility_mask: u8,
    alive_count: usize,
    high_water: usize,
    pub clear_color: Rgba32,
    pub lights: LightRig,
    pub light_system: LightSystem,
    pub use_light_system: bool,
    pub fog: FogConfig,
    pub shadow_plane: ShadowPlaneConfig,
    pub auto_sort_transparency: bool,
}

fn default_light_system_from_rig(rig: &LightRig) -> LightSystem {
    let mut sys = LightSystem::new(rig.ambient_rgb);
    let mut i = 0;
    while i < rig.lights.len() {
        let l = rig.lights[i];
        if l.enabled {
            sys.set_light(
                i,
                LightSlot {
                    enabled: true,
                    kind: LightType::Directional,
                    position: [0.0; 3],
                    direction: [l.direction.x, l.direction.y, l.direction.z],
                    diffuse: [
                        l.color[0] * l.intensity,
                        l.color[1] * l.intensity,
                        l.color[2] * l.intensity,
                    ],
                    specular: [0.0; 3],
                    shininess: 16.0,
                    attenuation: [1.0, 0.0, 0.0],
                },
            );
        }
        i += 1;
    }
    sys
}

impl<const MAX: usize> World<MAX> {
    pub fn new() -> Self {
        let mut uninit = core::mem::MaybeUninit::<Self>::uninit();
        // Safety: `init_in_place` initializes every field of `World<MAX>`.
        unsafe {
            Self::init_in_place(uninit.as_mut_ptr(), Rgba32::new(10, 16, 30, 0x80));
            uninit.assume_init()
        }
    }

    /// Safe in-place initialization of `World<MAX>` directly into a `MaybeUninit<Self>` slot.
    pub fn init_in_place_slot(
        dst: &mut core::mem::MaybeUninit<Self>,
        clear_color: Rgba32,
    ) -> &mut Self {
        // Safety: `init_in_place` writes every field of `World<MAX>`.
        unsafe {
            Self::init_in_place(dst.as_mut_ptr(), clear_color);
            dst.assume_init_mut()
        }
    }

    /// Initializes a `World<MAX>` directly in-place at `dst` without creating a full stack copy.
    ///
    /// # Safety
    /// `dst` must be valid, properly aligned, and writable for `size_of::<Self>()` bytes.
    pub unsafe fn init_in_place(dst: *mut Self, clear_color: Rgba32) {
        let mut i = 0;
        while i < MAX {
            unsafe {
                core::ptr::addr_of_mut!((*dst).active[i]).write(false);
                core::ptr::addr_of_mut!((*dst).generations[i]).write(0);
                core::ptr::addr_of_mut!((*dst).positions[i]).write(Vec4::point(0.0, 0.0, 0.0));
                core::ptr::addr_of_mut!((*dst).rotations[i]).write(Vec4::ZERO);
                core::ptr::addr_of_mut!((*dst).scales[i]).write([1.0, 1.0, 1.0]);
                core::ptr::addr_of_mut!((*dst).cached_models[i]).write(Mat4::IDENTITY);
                core::ptr::addr_of_mut!((*dst).dirty_models[i]).write(true);
                core::ptr::addr_of_mut!((*dst).radii[i]).write(1.0);
                core::ptr::addr_of_mut!((*dst).meshes[i]).write(None);
                core::ptr::addr_of_mut!((*dst).materials[i]).write(Material::Solid);
                core::ptr::addr_of_mut!((*dst).tex_functions[i]).write(TexFunction::Modulate);
                core::ptr::addr_of_mut!((*dst).primitives[i]).write(PrimitiveKind::Cube);
                core::ptr::addr_of_mut!((*dst).cast_shadows[i]).write(false);
                core::ptr::addr_of_mut!((*dst).colliders[i]).write(Collider::None);
                core::ptr::addr_of_mut!((*dst).layers[i]).write(1);
                core::ptr::addr_of_mut!((*dst).collision_masks[i]).write(0xFF);
            }
            i += 1;
        }
        let rig = LightRig::default_studio();
        let light_sys = default_light_system_from_rig(&rig);
        unsafe {
            core::ptr::addr_of_mut!((*dst).layer_visibility_mask).write(0xFF);
            core::ptr::addr_of_mut!((*dst).alive_count).write(0);
            core::ptr::addr_of_mut!((*dst).high_water).write(0);
            core::ptr::addr_of_mut!((*dst).clear_color).write(clear_color);
            core::ptr::addr_of_mut!((*dst).lights).write(rig);
            core::ptr::addr_of_mut!((*dst).light_system).write(light_sys);
            core::ptr::addr_of_mut!((*dst).use_light_system).write(false);
            core::ptr::addr_of_mut!((*dst).fog).write(FogConfig::DISABLED);
            core::ptr::addr_of_mut!((*dst).shadow_plane).write(ShadowPlaneConfig::DISABLED);
            core::ptr::addr_of_mut!((*dst).auto_sort_transparency).write(true);
        }
    }

    /// Instant O(N) scene reset preserving zero-leak deterministic memory across level transitions.
    pub fn clear(&mut self) {
        let mut i = 0;
        let limit = self.high_water.min(MAX);
        while i < limit {
            if self.active[i] {
                self.active[i] = false;
                self.generations[i] = self.generations[i].wrapping_add(1);
                self.meshes[i] = None;
                self.colliders[i] = Collider::None;
                self.cast_shadows[i] = false;
            }
            i += 1;
        }
        self.alive_count = 0;
        self.high_water = 0;
    }

    #[inline]
    pub const fn alive_count(&self) -> usize {
        self.alive_count
    }

    /// Returns the `ordinal`-th live entity handle (`0..alive_count()`).
    pub fn entity_at_ordinal(&self, ordinal: usize) -> Option<EntityId> {
        let mut seen = 0usize;
        let mut i = 0usize;
        while i < MAX {
            if self.active[i] {
                if seen == ordinal {
                    return Some(EntityId {
                        index: i as u16,
                        generation: self.generations[i],
                    });
                }
                seen += 1;
            }
            i += 1;
        }
        None
    }

    pub fn spawn(
        &mut self,
        position: Vec4,
        rotation_euler: [f32; 3],
        scale: f32,
        bounding_radius: f32,
        mesh: Option<MeshComponent>,
    ) -> Result<EntityId, SceneError> {
        let mut i = 0;
        while i < MAX {
            if !self.active[i] {
                self.active[i] = true;
                self.positions[i] = Vec4::point(position.x, position.y, position.z);
                self.rotations[i] = Vec4::dir(rotation_euler[0], rotation_euler[1], rotation_euler[2]);
                let s = scale.max(0.001);
                self.scales[i] = [s, s, s];
                self.dirty_models[i] = true;
                self.radii[i] = bounding_radius;
                self.meshes[i] = mesh;
                self.materials[i] = Material::Solid;
                self.tex_functions[i] = TexFunction::Modulate;
                self.primitives[i] = PrimitiveKind::Cube;
                self.cast_shadows[i] = false;
                self.colliders[i] = Collider::None;
                self.layers[i] = 1;
                self.collision_masks[i] = 0xFF;
                self.alive_count += 1;
                if i + 1 > self.high_water {
                    self.high_water = i + 1;
                }
                return Ok(EntityId {
                    index: i as u16,
                    generation: self.generations[i],
                });
            }
            i += 1;
        }
        Err(SceneError::WorldFull)
    }

    pub fn despawn(&mut self, id: EntityId) -> bool {
        let idx = id.index as usize;
        if idx < MAX && self.active[idx] && self.generations[idx] == id.generation {
            self.active[idx] = false;
            self.generations[idx] = self.generations[idx].wrapping_add(1);
            self.meshes[idx] = None;
            self.colliders[idx] = Collider::None;
            self.cast_shadows[idx] = false;
            self.alive_count -= 1;
            while self.high_water > 0 && !self.active[self.high_water - 1] {
                self.high_water -= 1;
            }
            true
        } else {
            false
        }
    }

    #[inline]
    pub fn is_alive(&self, id: EntityId) -> bool {
        let idx = id.index as usize;
        idx < MAX && self.active[idx] && self.generations[idx] == id.generation
    }

    pub fn position(&self, id: EntityId) -> Option<Vec4> {
        self.is_alive(id).then(|| self.positions[id.index as usize])
    }

    pub fn set_position(&mut self, id: EntityId, pos: Vec4) {
        if self.is_alive(id) {
            let idx = id.index as usize;
            let p = Vec4::point(pos.x, pos.y, pos.z);
            let cur = self.positions[idx];
            if cur.x != p.x || cur.y != p.y || cur.z != p.z {
                self.positions[idx] = p;
                self.dirty_models[idx] = true;
            }
        }
    }

    pub fn rotation(&self, id: EntityId) -> Option<Vec4> {
        self.is_alive(id).then(|| self.rotations[id.index as usize])
    }

    pub fn set_rotation(&mut self, id: EntityId, rot_euler: [f32; 3]) {
        if self.is_alive(id) {
            let idx = id.index as usize;
            let cur = self.rotations[idx];
            if cur.x != rot_euler[0] || cur.y != rot_euler[1] || cur.z != rot_euler[2] {
                self.rotations[idx] = Vec4::dir(rot_euler[0], rot_euler[1], rot_euler[2]);
                self.dirty_models[idx] = true;
            }
        }
    }

    /// Increments an entity's Euler rotation `(rx, ry, rz)` in radians.
    pub fn rotate_euler(&mut self, id: EntityId, rx: f32, ry: f32, rz: f32) {
        if self.is_alive(id) {
            let idx = id.index as usize;
            let r = &mut self.rotations[idx];
            r.x += rx;
            r.y += ry;
            r.z += rz;
            self.dirty_models[idx] = true;
        }
    }

    /// Translates an entity by `(dx, dy, dz)` in world space.
    pub fn move_by(&mut self, id: EntityId, dx: f32, dy: f32, dz: f32) {
        if self.is_alive(id) {
            let idx = id.index as usize;
            let p = &mut self.positions[idx];
            p.x += dx;
            p.y += dy;
            p.z += dz;
            self.dirty_models[idx] = true;
        }
    }

    /// Sets uniform scale for a live entity (clamped positive).
    pub fn set_scale(&mut self, id: EntityId, scale: f32) {
        let s = scale.max(0.001);
        self.set_scale_xyz(id, [s, s, s]);
    }

    /// Sets non-uniform `[sx, sy, sz]` scale for a live entity (each axis clamped positive).
    pub fn set_scale_xyz(&mut self, id: EntityId, scale: [f32; 3]) {
        if self.is_alive(id) {
            let idx = id.index as usize;
            let next = [
                scale[0].max(0.001),
                scale[1].max(0.001),
                scale[2].max(0.001),
            ];
            if self.scales[idx] != next {
                self.scales[idx] = next;
                self.dirty_models[idx] = true;
            }
        }
    }

    #[inline]
    pub fn scale_xyz(&self, id: EntityId) -> Option<[f32; 3]> {
        self.is_alive(id).then(|| self.scales[id.index as usize])
    }

    pub fn set_material(&mut self, id: EntityId, material: Material) {
        if self.is_alive(id) {
            self.materials[id.index as usize] = material;
        }
    }

    #[inline]
    pub fn material(&self, id: EntityId) -> Material {
        if self.is_alive(id) {
            self.materials[id.index as usize]
        } else {
            Material::Solid
        }
    }

    pub fn set_tex_function(&mut self, id: EntityId, tfx: TexFunction) {
        if self.is_alive(id) {
            self.tex_functions[id.index as usize] = tfx;
        }
    }

    #[inline]
    pub fn tex_function(&self, id: EntityId) -> TexFunction {
        if self.is_alive(id) {
            self.tex_functions[id.index as usize]
        } else {
            TexFunction::Modulate
        }
    }

    pub fn set_primitive(&mut self, id: EntityId, prim: PrimitiveKind) {
        if self.is_alive(id) {
            let idx = id.index as usize;
            self.primitives[idx] = prim;
            self.radii[idx] = prim.base_radius();
        }
    }

    #[inline]
    pub fn primitive(&self, id: EntityId) -> PrimitiveKind {
        if self.is_alive(id) {
            self.primitives[id.index as usize]
        } else {
            PrimitiveKind::Cube
        }
    }

    pub fn set_cast_shadow(&mut self, id: EntityId, casts: bool) {
        if self.is_alive(id) {
            self.cast_shadows[id.index as usize] = casts;
        }
    }

    #[inline]
    pub fn cast_shadow(&self, id: EntityId) -> bool {
        self.is_alive(id) && self.cast_shadows[id.index as usize]
    }

    pub fn set_collider(&mut self, id: EntityId, collider: Collider) {
        if self.is_alive(id) {
            self.colliders[id.index as usize] = collider;
        }
    }

    #[inline]
    pub fn collider(&self, id: EntityId) -> Collider {
        if self.is_alive(id) {
            self.colliders[id.index as usize]
        } else {
            Collider::None
        }
    }

    pub fn for_each_collider<F: FnMut(EntityId, [f32; 3], Collider)>(&self, mut f: F) {
        let mut i = 0;
        let limit = self.high_water.min(MAX);
        while i < limit {
            if self.active[i] && !matches!(self.colliders[i], Collider::None) {
                let p = self.positions[i];
                let id = EntityId {
                    index: i as u16,
                    generation: self.generations[i],
                };
                f(id, [p.x, p.y, p.z], self.colliders[i]);
            }
            i += 1;
        }
    }

    pub fn set_visible(&mut self, id: EntityId, visible: bool) {
        if self.is_alive(id) {
            if let Some(mesh) = &mut self.meshes[id.index as usize] {
                mesh.visible = visible;
            }
        }
    }

    #[inline]
    pub fn tint(&self, id: EntityId) -> Option<Rgba32> {
        if self.is_alive(id) {
            self.meshes[id.index as usize].map(|m| m.tint)
        } else {
            None
        }
    }

    pub fn set_tint(&mut self, id: EntityId, tint: Rgba32) {
        if self.is_alive(id) {
            if let Some(mesh) = &mut self.meshes[id.index as usize] {
                mesh.tint = tint;
            }
        }
    }

    /// Assigns an entity to render/collision layer `0..=7`.
    pub fn set_entity_layer(&mut self, id: EntityId, layer: u8) {
        if self.is_alive(id) {
            self.layers[id.index as usize] = layer & 0x07;
        }
    }

    #[inline]
    pub fn entity_layer(&self, id: EntityId) -> Option<u8> {
        self.is_alive(id).then(|| self.layers[id.index as usize])
    }

    /// Sets the 8-bit collision layer bitmask checked by `entities_collide_layers`.
    pub fn set_collision_mask(&mut self, id: EntityId, mask: u8) {
        if self.is_alive(id) {
            self.collision_masks[id.index as usize] = mask;
        }
    }

    #[inline]
    pub fn collision_mask(&self, id: EntityId) -> Option<u8> {
        self.is_alive(id)
            .then(|| self.collision_masks[id.index as usize])
    }

    #[inline]
    pub fn set_layer_visible(&mut self, layer: u8, visible: bool) {
        let bit = 1u8 << (layer & 0x07);
        if visible {
            self.layer_visibility_mask |= bit;
        } else {
            self.layer_visibility_mask &= !bit;
        }
    }

    #[inline]
    pub const fn is_layer_visible(&self, layer: u8) -> bool {
        (self.layer_visibility_mask & (1u8 << (layer & 0x07))) != 0
    }

    #[inline]
    pub const fn layer_visibility_mask(&self) -> u8 {
        self.layer_visibility_mask
    }

    /// Returns `true` when both entities are alive and `a`'s collision mask includes `b`'s layer.
    pub fn entities_collide_layers(&self, a: EntityId, b: EntityId) -> bool {
        if !self.is_alive(a) || !self.is_alive(b) {
            return false;
        }
        let mask_a = self.collision_masks[a.index as usize];
        let bit_b = 1u8 << (self.layers[b.index as usize] & 0x07);
        (mask_a & bit_b) != 0
    }

    /// Returns `true` when both entities are alive and each includes the other's layer in its mask.
    pub fn entities_collide_layers_mutual(&self, a: EntityId, b: EntityId) -> bool {
        self.entities_collide_layers(a, b) && self.entities_collide_layers(b, a)
    }

    pub fn mesh(&self, id: EntityId) -> Option<MeshComponent> {
        if self.is_alive(id) {
            self.meshes[id.index as usize]
        } else {
            None
        }
    }

    /// Recomputes cached `Mat4` model matrices only for entities whose transform changed since last flush.
    pub fn flush_dirty_transforms(&mut self) {
        let mut i = 0;
        let limit = self.high_water.min(MAX);
        while i < limit {
            if self.active[i] && self.dirty_models[i] {
                let p = self.positions[i];
                let r = self.rotations[i];
                let s = self.scales[i];
                self.cached_models[i] = Mat4::from_trs_euler([p.x, p.y, p.z], [r.x, r.y, r.z], s);
                self.dirty_models[i] = false;
            }
            i += 1;
        }
    }

    /// Returns cached `T * Ry * Rx * Rz * S` model matrix for a live entity (computes on demand if dirty).
    pub fn model_matrix(&self, id: EntityId) -> Option<Mat4> {
        if !self.is_alive(id) {
            return None;
        }
        let idx = id.index as usize;
        if !self.dirty_models[idx] {
            return Some(self.cached_models[idx]);
        }
        let p = self.positions[idx];
        let r = self.rotations[idx];
        let s = self.scales[idx];
        Some(Mat4::from_trs_euler([p.x, p.y, p.z], [r.x, r.y, r.z], s))
    }

    pub fn bounding_sphere(&self, id: EntityId) -> Option<BoundingSphere> {
        if !self.is_alive(id) {
            return None;
        }
        let idx = id.index as usize;
        let s = self.scales[idx];
        let max_s = s[0].max(s[1]).max(s[2]);
        Some(BoundingSphere::new(
            self.positions[idx],
            self.radii[idx] * max_s,
        ))
    }

    pub fn entities_overlap_spheres(&self, a: EntityId, b: EntityId) -> bool {
        let (Some(sa), Some(sb)) = (self.bounding_sphere(a), self.bounding_sphere(b)) else {
            return false;
        };
        sa.intersects(sb)
    }

    pub fn aabb(&self, id: EntityId) -> Option<Aabb> {
        let s = self.bounding_sphere(id)?;
        Some(Aabb::from_center_radius(s.center, s.radius))
    }

    /// Invokes `visitor(id, position, bounding_radius, mesh)` for visible entities on visible layers.
    pub fn for_each_renderable<F: FnMut(EntityId, Vec4, f32, MeshComponent)>(&self, mut f: F) {
        self.for_each_renderable_layered(|id, pos, radius, mesh, _layer| f(id, pos, radius, mesh));
    }

    /// Invokes `visitor(id, position, bounding_radius, mesh, layer)` for visible entities on visible layers.
    pub fn for_each_renderable_layered<F: FnMut(EntityId, Vec4, f32, MeshComponent, u8)>(
        &self,
        mut f: F,
    ) {
        let mut i = 0;
        let limit = self.high_water.min(MAX);
        while i < limit {
            if self.active[i] {
                let layer = self.layers[i] & 0x07;
                if (self.layer_visibility_mask & (1u8 << layer)) != 0 {
                    if let Some(mesh) = self.meshes[i] {
                        if mesh.visible {
                            let id = EntityId {
                                index: i as u16,
                                generation: self.generations[i],
                            };
                            let s = self.scales[i];
                            let max_s = s[0].max(s[1]).max(s[2]);
                            f(id, self.positions[i], self.radii[i] * max_s, mesh, layer);
                        }
                    }
                }
            }
            i += 1;
        }
    }
}

impl<const MAX: usize> Default for World<MAX> {
    fn default() -> Self {
        Self::new()
    }
}
