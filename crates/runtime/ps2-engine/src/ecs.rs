//! Cache-friendly SoA (Structure-of-Arrays) fixed-capacity ECS `World` with generational IDs
//! and zero-allocation `.ps2scene` binary loading.

use ps2_formats::scene::decode_entity_flags;
use ps2_formats::{FormatError, Ps2SceneEntity, Ps2SceneHeader, Ps2SceneLight, Rgba32};
use ps2_vu::math::{Mat4, Vec4};

use crate::collision::{Aabb, BoundingSphere};
use crate::light::{DirectionalLight, LightRig};

/// Generational handle preventing dangling entity references across scene edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityId {
    pub index: u16,
    pub generation: u16,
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
    Format(FormatError),
    TruncatedPayload,
}

/// Zero-allocation Structure-of-Arrays scene world aligned for R5900 cache lines & VU0 math.
pub struct World<const MAX: usize> {
    active: [bool; MAX],
    generations: [u16; MAX],
    positions: [Vec4; MAX],
    rotations: [Vec4; MAX],
    scales: [f32; MAX],
    radii: [f32; MAX],
    meshes: [Option<MeshComponent>; MAX],
    layers: [u8; MAX],
    collision_masks: [u8; MAX],
    layer_visibility_mask: u8,
    alive_count: usize,
    pub clear_color: Rgba32,
    pub lights: LightRig,
}

impl<const MAX: usize> World<MAX> {
    pub fn new() -> Self {
        Self {
            active: [false; MAX],
            generations: [0; MAX],
            positions: [Vec4::point(0.0, 0.0, 0.0); MAX],
            rotations: [Vec4::ZERO; MAX],
            scales: [1.0; MAX],
            radii: [1.0; MAX],
            meshes: [None; MAX],
            layers: [1; MAX],
            collision_masks: [0xFF; MAX],
            layer_visibility_mask: 0xFF,
            alive_count: 0,
            clear_color: Rgba32::new(10, 16, 30, 0x80),
            lights: LightRig::default_studio(),
        }
    }

    /// Instant O(N) scene reset preserving zero-leak deterministic memory (Pyrite64 `LevelArena` model).
    pub fn clear(&mut self) {
        let mut i = 0;
        while i < MAX {
            if self.active[i] {
                self.active[i] = false;
                self.generations[i] = self.generations[i].wrapping_add(1);
                self.meshes[i] = None;
            }
            i += 1;
        }
        self.alive_count = 0;
    }

    #[inline]
    pub const fn alive_count(&self) -> usize {
        self.alive_count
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
                self.scales[i] = scale;
                self.radii[i] = bounding_radius;
                self.meshes[i] = mesh;
                self.layers[i] = 1;
                self.collision_masks[i] = 0xFF;
                self.alive_count += 1;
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
            self.alive_count -= 1;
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
            self.positions[id.index as usize] = Vec4::point(pos.x, pos.y, pos.z);
        }
    }

    pub fn rotation(&self, id: EntityId) -> Option<Vec4> {
        self.is_alive(id).then(|| self.rotations[id.index as usize])
    }

    pub fn set_rotation(&mut self, id: EntityId, rot_euler: [f32; 3]) {
        if self.is_alive(id) {
            self.rotations[id.index as usize] = Vec4::dir(rot_euler[0], rot_euler[1], rot_euler[2]);
        }
    }

    /// Increments an entity's Euler rotation `(rx, ry, rz)` in radians.
    pub fn rotate_euler(&mut self, id: EntityId, rx: f32, ry: f32, rz: f32) {
        if self.is_alive(id) {
            let r = &mut self.rotations[id.index as usize];
            r.x += rx;
            r.y += ry;
            r.z += rz;
        }
    }

    /// Translates an entity by `(dx, dy, dz)` in world space.
    pub fn move_by(&mut self, id: EntityId, dx: f32, dy: f32, dz: f32) {
        if self.is_alive(id) {
            let p = &mut self.positions[id.index as usize];
            p.x += dx;
            p.y += dy;
            p.z += dz;
        }
    }

    /// Sets uniform scale for a live entity (clamped positive).
    pub fn set_scale(&mut self, id: EntityId, scale: f32) {
        if self.is_alive(id) {
            self.scales[id.index as usize] = scale.max(0.001);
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

    pub fn mesh(&self, id: EntityId) -> Option<MeshComponent> {
        if self.is_alive(id) {
            self.meshes[id.index as usize]
        } else {
            None
        }
    }

    /// Computes `T * Ry * Rx * Rz * S` model matrix for a live entity.
    pub fn model_matrix(&self, id: EntityId) -> Option<Mat4> {
        if !self.is_alive(id) {
            return None;
        }
        let idx = id.index as usize;
        let p = self.positions[idx];
        let r = self.rotations[idx];
        let s = self.scales[idx];
        let scale_mat = Mat4 {
            cols: [
                Vec4::new(s, 0.0, 0.0, 0.0),
                Vec4::new(0.0, s, 0.0, 0.0),
                Vec4::new(0.0, 0.0, s, 0.0),
                Vec4::new(0.0, 0.0, 0.0, 1.0),
            ],
        };
        let rot = Mat4::rotation_y(r.y)
            .mul_mat4(&Mat4::rotation_x(r.x))
            .mul_mat4(&Mat4::rotation_z(r.z));
        Some(Mat4::translation(p.x, p.y, p.z).mul_mat4(&rot).mul_mat4(&scale_mat))
    }

    pub fn bounding_sphere(&self, id: EntityId) -> Option<BoundingSphere> {
        if !self.is_alive(id) {
            return None;
        }
        let idx = id.index as usize;
        Some(BoundingSphere::new(
            self.positions[idx],
            self.radii[idx] * self.scales[idx],
        ))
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
        while i < MAX {
            if self.active[i] {
                let layer = self.layers[i] & 0x07;
                if (self.layer_visibility_mask & (1u8 << layer)) != 0 {
                    if let Some(mesh) = self.meshes[i] {
                        if mesh.visible {
                            let id = EntityId {
                                index: i as u16,
                                generation: self.generations[i],
                            };
                            f(id, self.positions[i], self.radii[i] * self.scales[i], mesh, layer);
                        }
                    }
                }
            }
            i += 1;
        }
    }

    /// Clears the world and hydrates entities + lights from a binary `.ps2scene` slice.
    pub fn load_scene_bytes(&mut self, bytes: &[u8]) -> Result<usize, SceneError> {
        let header = Ps2SceneHeader::from_le_bytes(bytes).map_err(SceneError::Format)?;
        let entities_bytes = (header.entity_count as usize) * Ps2SceneEntity::SIZE;
        let lights_bytes = (header.light_count as usize) * Ps2SceneLight::SIZE;
        let needed = Ps2SceneHeader::SIZE + entities_bytes + lights_bytes;
        if bytes.len() < needed {
            return Err(SceneError::TruncatedPayload);
        }

        self.clear();
        self.clear_color = header.clear_color;
        self.lights.ambient_rgb = header.ambient_rgb;
        self.lights.clear_lights();

        let mut offset = Ps2SceneHeader::SIZE;
        let mut e = 0usize;
        while e < header.entity_count as usize {
            let rec = Ps2SceneEntity::from_le_bytes(&bytes[offset..offset + Ps2SceneEntity::SIZE])
                .map_err(SceneError::Format)?;
            let (visible, layer) = decode_entity_flags(rec.flags);
            let spawned = self.spawn(
                Vec4::point(rec.position[0], rec.position[1], rec.position[2]),
                [rec.rot_x, rec.rot_y, rec.rot_z],
                rec.scale_uniform,
                rec.bounding_radius,
                Some(MeshComponent {
                    mesh_hash: rec.mesh_hash,
                    tex_hash: rec.tex_hash,
                    tint: rec.tint,
                    visible,
                }),
            )?;
            self.set_entity_layer(spawned, layer);
            offset += Ps2SceneEntity::SIZE;
            e += 1;
        }

        let mut l = 0usize;
        while l < header.light_count as usize {
            let rec = Ps2SceneLight::from_le_bytes(&bytes[offset..offset + Ps2SceneLight::SIZE])
                .map_err(SceneError::Format)?;
            self.lights.set_light(
                l,
                DirectionalLight::new(
                    Vec4::dir(rec.direction[0], rec.direction[1], rec.direction[2]),
                    rec.color,
                    rec.intensity,
                ),
            );
            offset += Ps2SceneLight::SIZE;
            l += 1;
        }

        Ok(header.entity_count as usize)
    }
}

impl<const MAX: usize> Default for World<MAX> {
    fn default() -> Self {
        Self::new()
    }
}
