//! Layer control, entity layer assignment, and collision-mask helpers for `ps2::prelude::*`.

use ps2_engine::ecs::EntityId;
use ps2_engine::layers::Layer;

use crate::rt;

/// Enables or disables automatic frame-end layer sorting (`Layer 0..=7`).
#[inline]
pub fn enable_layers(enabled: bool) {
    rt::with_app(|app| app.enable_layers(enabled));
}

/// Returns `true` when deferred layer sorting (`Layer 0..=7`) is enabled.
#[inline]
pub fn layers_enabled() -> bool {
    rt::with_app(|app| app.layers_enabled())
}

/// Selects the active submission layer for subsequent 2D/UI/mesh draw calls.
#[inline]
pub fn set_layer(layer: Layer) {
    rt::with_app(|app| app.set_layer(layer));
}

/// Returns the currently active submission layer.
#[inline]
pub fn current_layer() -> Layer {
    rt::with_app(|app| app.current_layer())
}

/// Returns how many draw commands were dropped in the current frame due to layer queue capacity.
#[inline]
pub fn dropped_layer_cmds() -> usize {
    rt::with_app(|app| app.dropped_layer_cmds())
}

/// Executes `f` with `layer` active, restoring the previous layer afterwards (even on unwind)
/// without holding `&mut Ps2App`.
#[inline]
pub fn on_layer(layer: Layer, f: impl FnOnce()) {
    struct RestoreLayer(Layer);
    impl Drop for RestoreLayer {
        fn drop(&mut self) {
            let _ = rt::try_with_app(|app| app.set_layer(self.0));
        }
    }
    let _guard = RestoreLayer(current_layer());
    set_layer(layer);
    f();
}

/// Shows or hides all 2D/3D rendering belonging to `layer`.
#[inline]
pub fn set_layer_visible(layer: Layer, visible: bool) {
    rt::with_app(|app| app.set_layer_visible(layer, visible));
}

/// Returns whether `layer` is currently visible.
#[inline]
pub fn is_layer_visible(layer: Layer) -> bool {
    rt::with_app(|app| app.is_layer_visible(layer))
}

/// Assigns a 3D entity to one of the 8 hardware layers (`Layer::Background ..= Layer::Debug`).
#[inline]
pub fn set_entity_layer(id: EntityId, layer: Layer) {
    rt::with_app(|app| app.set_entity_layer(id, layer));
}

/// Reads the assigned [`Layer`] of `id`.
#[inline]
pub fn entity_layer(id: EntityId) -> Layer {
    rt::with_app(|app| app.entity_layer(id))
}

/// Sets the 8-bit collision interaction mask of `id` (bit `k` matches entities in `Layer k`).
#[inline]
pub fn set_collision_mask(id: EntityId, mask: u8) {
    rt::with_app(|app| app.set_collision_mask(id, mask));
}

/// Returns `true` when `a`'s collision mask includes `b`'s layer.
#[inline]
pub fn entities_collide_layers(a: EntityId, b: EntityId) -> bool {
    rt::with_app(|app| app.entities_collide_layers(a, b))
}

/// Returns `true` when entities `a` and `b` mutually match each other's layer & collision masks.
#[inline]
pub fn entities_collide_layers_mutual(a: EntityId, b: EntityId) -> bool {
    rt::with_app(|app| app.entities_collide_layers_mutual(a, b))
}