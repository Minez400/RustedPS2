//! Fluent single-lock 3D [`Entity`] spawn builder and [`EntityExt`] methods on [`EntityId`].

use ps2_engine::app::Ps2App;
use ps2_engine::ecs::EntityId;
use ps2_engine::layers::Layer;
use ps2_engine::material::Material;
use ps2_engine::physics::Collider;
use ps2_engine::primitives3d::PrimitiveKind;
use ps2_formats::Rgba32;
use ps2_gs::tex_regs::TexFunction;

use crate::api::WHITE;
use crate::rt;

/// Single-lock fluent builder for spawning a configured 3D entity in one call.
#[derive(Clone, Copy, Debug)]
pub struct Entity {
    pos: [f32; 3],
    scale: [f32; 3],
    rot: [f32; 3],
    kind: PrimitiveKind,
    tint: Rgba32,
    material: Material,
    tex_fn: Option<TexFunction>,
    cast_shadow: bool,
    collider: Option<Collider>,
    layer: Option<Layer>,
    collision_mask: Option<u8>,
    visible: bool,
}

impl Entity {
    /// Starts building a uniform cube centered at `pos` with **half-extent** `half_extent`
    /// (total edge length = `half_extent * 2.0`). For total `[width, height, depth]` dimensions,
    /// prefer [`Entity::box_mesh`].
    #[inline]
    pub fn cube(pos: impl Into<[f32; 3]>, half_extent: f32) -> Self {
        Self::primitive(
            pos,
            [half_extent, half_extent, half_extent],
            PrimitiveKind::Cube,
        )
    }

    /// Starts building a box centered at `pos` with **total** dimensions `[width, height, depth]`
    /// (internally converted to half-extents `[w/2, h/2, d/2]`).
    #[inline]
    pub fn box_mesh(pos: impl Into<[f32; 3]>, size: impl Into<[f32; 3]>) -> Self {
        let s = size.into();
        Self::primitive(pos, [s[0] * 0.5, s[1] * 0.5, s[2] * 0.5], PrimitiveKind::Cube)
    }

    /// Starts building a horizontal `+Y` plane centered at `pos` with total size `[width_x, depth_z]`.
    #[inline]
    pub fn plane(pos: impl Into<[f32; 3]>, size_xz: impl Into<[f32; 2]>) -> Self {
        let s = size_xz.into();
        Self::primitive(pos, [s[0] * 0.5, 1.0, s[1] * 0.5], PrimitiveKind::Plane)
    }

    /// Starts building a vertical cylinder centered at `pos` with `radius` and total `height`.
    #[inline]
    pub fn cylinder(pos: impl Into<[f32; 3]>, radius: f32, height: f32) -> Self {
        Self::primitive(
            pos,
            [radius, height * 0.5, radius],
            PrimitiveKind::DEFAULT_CYLINDER,
        )
    }

    /// Starts building a UV sphere centered at `pos` with `radius`.
    #[inline]
    pub fn sphere(pos: impl Into<[f32; 3]>, radius: f32) -> Self {
        Self::primitive(
            pos,
            [radius, radius, radius],
            PrimitiveKind::DEFAULT_SPHERE,
        )
    }

    /// Starts building any [`PrimitiveKind`] with explicit half-extents `scale_xyz`.
    #[inline]
    pub fn primitive(
        pos: impl Into<[f32; 3]>,
        scale_xyz: impl Into<[f32; 3]>,
        kind: PrimitiveKind,
    ) -> Self {
        Self {
            pos: pos.into(),
            scale: scale_xyz.into(),
            rot: [0.0; 3],
            kind,
            tint: WHITE,
            material: Material::Solid,
            tex_fn: None,
            cast_shadow: false,
            collider: None,
            layer: None,
            collision_mask: None,
            visible: true,
        }
    }

    #[inline]
    pub fn rot(mut self, rot: impl Into<[f32; 3]>) -> Self {
        self.rot = rot.into();
        self
    }

    #[inline]
    pub fn scale(mut self, uniform: f32) -> Self {
        self.scale = [uniform, uniform, uniform];
        self
    }

    #[inline]
    pub fn scale_xyz(mut self, scale: impl Into<[f32; 3]>) -> Self {
        self.scale = scale.into();
        self
    }

    #[inline]
    pub const fn tint(mut self, tint: Rgba32) -> Self {
        self.tint = tint;
        self
    }

    #[inline]
    pub const fn material(mut self, material: Material) -> Self {
        self.material = material;
        self
    }

    #[inline]
    pub const fn tex_function(mut self, tfx: TexFunction) -> Self {
        self.tex_fn = Some(tfx);
        self
    }

    #[inline]
    pub const fn cast_shadow(mut self, casts: bool) -> Self {
        self.cast_shadow = casts;
        self
    }

    #[inline]
    pub const fn collider(mut self, collider: Collider) -> Self {
        self.collider = Some(collider);
        self
    }

    /// Assigns this entity to one of the 8 hardware layers (`Layer::Background ..= Layer::Debug`).
    #[inline]
    pub const fn layer(mut self, layer: Layer) -> Self {
        self.layer = Some(layer);
        self
    }

    /// Sets the 8-bit collision interaction mask (bit `k` matches entities on `Layer k`).
    #[inline]
    pub const fn collision_mask(mut self, mask: u8) -> Self {
        self.collision_mask = Some(mask);
        self
    }

    #[inline]
    pub const fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Spawns the entity and applies all configured components under a single runtime lock.
    pub fn try_spawn(self) -> Option<EntityId> {
        rt::with_app(|app| {
            let id = app.spawn_primitive(self.pos, self.scale, self.kind, self.tint, self.material)?;
            if self.rot != [0.0; 3] {
                app.set_entity_rot(id, self.rot);
            }
            if let Some(tfx) = self.tex_fn {
                app.world.set_tex_function(id, tfx);
            }
            if self.cast_shadow {
                app.world.set_cast_shadow(id, true);
            }
            if let Some(col) = self.collider {
                app.world.set_collider(id, col);
            }
            if let Some(layer) = self.layer {
                app.set_entity_layer(id, layer);
            }
            if let Some(mask) = self.collision_mask {
                app.set_collision_mask(id, mask);
            }
            if !self.visible {
                app.set_entity_visible(id, false);
            }
            Some(id)
        })
    }

    /// Spawns the entity, returning [`EntityId::INVALID`] if the world is full.
    #[inline]
    pub fn spawn(self) -> EntityId {
        self.try_spawn().unwrap_or(EntityId::INVALID)
    }
}

/// Scoped single-lock mutator passed to [`EntityExt::update`].
pub struct EntityEdit<'a> {
    app: &'a mut Ps2App,
    id: EntityId,
}

impl EntityEdit<'_> {
    #[inline]
    pub fn pos(&mut self, pos: impl Into<[f32; 3]>) -> &mut Self {
        self.app.set_entity_pos(self.id, pos.into());
        self
    }

    #[inline]
    pub fn move_by(&mut self, dx: f32, dy: f32, dz: f32) -> &mut Self {
        self.app.move_entity(self.id, dx, dy, dz);
        self
    }

    #[inline]
    pub fn rot(&mut self, rot: impl Into<[f32; 3]>) -> &mut Self {
        self.app.set_entity_rot(self.id, rot.into());
        self
    }

    #[inline]
    pub fn rotate(&mut self, rx: f32, ry: f32, rz: f32) -> &mut Self {
        self.app.rotate_entity(self.id, rx, ry, rz);
        self
    }

    #[inline]
    pub fn scale(&mut self, uniform: f32) -> &mut Self {
        self.app.set_entity_scale(self.id, uniform);
        self
    }

    #[inline]
    pub fn scale_xyz(&mut self, scale: impl Into<[f32; 3]>) -> &mut Self {
        self.app.set_entity_scale_xyz(self.id, scale.into());
        self
    }

    #[inline]
    pub fn tint(&mut self, tint: Rgba32) -> &mut Self {
        self.app.set_entity_tint(self.id, tint);
        self
    }

    #[inline]
    pub fn material(&mut self, material: Material) -> &mut Self {
        self.app.world.set_material(self.id, material);
        self
    }

    #[inline]
    pub fn tex_function(&mut self, tfx: TexFunction) -> &mut Self {
        self.app.world.set_tex_function(self.id, tfx);
        self
    }

    #[inline]
    pub fn cast_shadow(&mut self, casts: bool) -> &mut Self {
        self.app.world.set_cast_shadow(self.id, casts);
        self
    }

    #[inline]
    pub fn collider(&mut self, col: Collider) -> &mut Self {
        self.app.world.set_collider(self.id, col);
        self
    }

    #[inline]
    pub fn layer(&mut self, layer: Layer) -> &mut Self {
        self.app.set_entity_layer(self.id, layer);
        self
    }

    #[inline]
    pub fn collision_mask(&mut self, mask: u8) -> &mut Self {
        self.app.set_collision_mask(self.id, mask);
        self
    }

    #[inline]
    pub fn visible(&mut self, visible: bool) -> &mut Self {
        self.app.set_entity_visible(self.id, visible);
        self
    }
}

/// Ergonomic entity operations directly on [`EntityId`] (`use ps2::prelude::*;`).
pub trait EntityExt: Sized {
    /// Applies multiple property updates under a single runtime lock.
    fn update(self, f: impl FnOnce(&mut EntityEdit<'_>));
    fn pos(self) -> Option<[f32; 3]>;
    fn set_pos(self, pos: impl Into<[f32; 3]>);
    fn set_rot(self, rot: impl Into<[f32; 3]>);
    fn set_scale(self, uniform: f32);
    fn set_scale_xyz(self, scale: impl Into<[f32; 3]>);
    fn set_tint(self, tint: Rgba32);
    fn set_material(self, material: Material);
    fn set_visible(self, visible: bool);
    fn is_alive(&self) -> bool;
    fn despawn(self) -> bool;
}

impl EntityExt for EntityId {
    #[inline]
    fn update(self, f: impl FnOnce(&mut EntityEdit<'_>)) {
        rt::with_app(|app| {
            let mut edit = EntityEdit { app, id: self };
            f(&mut edit);
        });
    }

    #[inline]
    fn pos(self) -> Option<[f32; 3]> {
        rt::with_app(|app| app.entity_pos(self))
    }

    #[inline]
    fn set_pos(self, pos: impl Into<[f32; 3]>) {
        let p = pos.into();
        rt::with_app(|app| app.set_entity_pos(self, p));
    }

    #[inline]
    fn set_rot(self, rot: impl Into<[f32; 3]>) {
        let r = rot.into();
        rt::with_app(|app| app.set_entity_rot(self, r));
    }

    #[inline]
    fn set_scale(self, uniform: f32) {
        rt::with_app(|app| app.set_entity_scale(self, uniform));
    }

    #[inline]
    fn set_scale_xyz(self, scale: impl Into<[f32; 3]>) {
        let s = scale.into();
        rt::with_app(|app| app.set_entity_scale_xyz(self, s));
    }

    #[inline]
    fn set_tint(self, tint: Rgba32) {
        rt::with_app(|app| app.set_entity_tint(self, tint));
    }

    #[inline]
    fn set_material(self, material: Material) {
        rt::with_app(|app| app.world.set_material(self, material));
    }

    #[inline]
    fn set_visible(self, visible: bool) {
        rt::with_app(|app| app.set_entity_visible(self, visible));
    }

    #[inline]
    fn is_alive(&self) -> bool {
        rt::with_app(|app| app.is_alive(*self))
    }

    #[inline]
    fn despawn(self) -> bool {
        rt::with_app(|app| app.despawn(self))
    }
}
