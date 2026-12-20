//! Modelagens 3D modulares multi-peca para Cube Jumper (`src/models/`).

pub mod checkpoint;
pub mod goal_portal;

use ps2::prelude::*;

pub use checkpoint::{CheckpointAnchor, CheckpointTotemRig, MAX_CHECKPOINT_TOTEMS};
pub use goal_portal::GoalPortalRig;

/// Spawna uma gema facetada (octaedro/diamante 4x6) com material texturizado.
pub fn spawn_faceted_gem(pos: [f32; 3], radius: f32, mat: Material, tint: Rgba32) -> EntityId {
    Entity::primitive(
        pos,
        [radius, radius * 1.32, radius],
        PrimitiveKind::Sphere {
            stacks: 4,
            slices: 6,
        },
    )
    .material(mat)
    .tint(tint)
    .spawn()
}
