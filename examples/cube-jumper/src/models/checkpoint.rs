//! Modelagem 3D do Totem de Checkpoint (pedestal escalonado, obelisco, cristal central e 2 satelites orbitais).

use ps2::prelude::*;

use crate::assets::GameAssets;
use crate::levels::PlatformKind;
use crate::lighting::{bright_tint, tex_tint};

use super::spawn_faceted_gem;

pub const MAX_CHECKPOINT_TOTEMS: usize = 3;

/// Ancora de um Totem de Checkpoint 3D posicionado na borda segura do hub.
#[derive(Clone, Copy)]
pub struct CheckpointAnchor {
    pub pos: [f32; 3],
}

#[derive(Clone, Copy)]
struct TotemSlot {
    base: EntityId,
    pillar: EntityId,
    gem: EntityId,
    sat_a: EntityId,
    sat_b: EntityId,
    pos: [f32; 3],
    active_slot: bool,
}

/// Ate 3 Totens de Checkpoint 3D permanentes + feixe luminoso suave no checkpoint ativo.
pub struct CheckpointTotemRig {
    slots: [TotemSlot; MAX_CHECKPOINT_TOTEMS],
    active_beam: EntityId,
}

impl CheckpointTotemRig {
    pub fn init(assets: &GameAssets) -> Self {
        let stone_mat = assets.platform_material(PlatformKind::Solid, false);
        let pillar_mat = assets.monolith_material();
        let crystal_mat = assets.crystal_material();

        let make_slot = || {
            let base = Entity::cube([0.0, -50.0, 0.0], 1.0)
                .scale_xyz([0.30, 0.08, 0.30])
                .material(stone_mat)
                .tint(tex_tint(rgb(180, 212, 240)))
                .visible(false)
                .spawn();
            let pillar = Entity::cube([0.0, -50.0, 0.0], 1.0)
                .scale_xyz([0.10, 0.36, 0.10])
                .material(pillar_mat)
                .tint(tex_tint(rgb(156, 196, 232)))
                .visible(false)
                .spawn();
            let gem = spawn_faceted_gem(
                [0.0, -50.0, 0.0],
                0.22,
                crystal_mat,
                bright_tint(rgb(120, 206, 255)),
            );
            gem.set_visible(false);
            let sat_a = spawn_faceted_gem(
                [0.0, -50.0, 0.0],
                0.085,
                crystal_mat,
                bright_tint(rgb(150, 224, 255)),
            );
            sat_a.set_visible(false);
            let sat_b = spawn_faceted_gem(
                [0.0, -50.0, 0.0],
                0.085,
                crystal_mat,
                bright_tint(rgb(150, 224, 255)),
            );
            sat_b.set_visible(false);
            TotemSlot {
                base,
                pillar,
                gem,
                sat_a,
                sat_b,
                pos: [0.0; 3],
                active_slot: false,
            }
        };

        let slots = [make_slot(), make_slot(), make_slot()];
        let active_beam = Entity::cube([0.0, -50.0, 0.0], 1.0)
            .scale_xyz([0.09, 0.90, 0.09])
            .material(crystal_mat)
            .tint(rgba(96, 255, 192, 0x3A))
            .visible(false)
            .spawn();

        Self { slots, active_beam }
    }

    pub fn load_anchors(&mut self, anchors: &[CheckpointAnchor]) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if let Some(&anc) = anchors.get(i) {
                slot.active_slot = true;
                slot.pos = anc.pos;
                let [x, y, z] = anc.pos;
                slot.base.update(|e| {
                    e.visible(true).pos([x, y + 0.08, z]).rot([0.0, 0.785, 0.0]);
                });
                slot.pillar.update(|e| {
                    e.visible(true).pos([x, y + 0.50, z]).rot([0.0, 0.785, 0.0]);
                });
                slot.gem.set_visible(true);
                slot.sat_a.set_visible(true);
                slot.sat_b.set_visible(true);
            } else {
                slot.active_slot = false;
                slot.base.set_visible(false);
                slot.pillar.set_visible(false);
                slot.gem.set_visible(false);
                slot.sat_a.set_visible(false);
                slot.sat_b.set_visible(false);
            }
        }
        self.active_beam.set_visible(false);
    }

    pub fn update(&self, t: f32, active_cp: Option<[f32; 3]>) {
        let mut beam_pos: Option<[f32; 3]> = None;

        for (i, slot) in self.slots.iter().enumerate() {
            if !slot.active_slot {
                continue;
            }
            let [x, y, z] = slot.pos;
            let phase = (i as f32) * 1.3;
            let is_active = active_cp.is_some_and(|cp| {
                let dx = cp[0] - x;
                let dy = cp[1] - y;
                let dz = cp[2] - z;
                dx * dx + dy * dy + dz * dz < 14.0
            });

            if is_active {
                beam_pos = Some(slot.pos);
                let bob = 0.10 * sin(t * 3.8 + phase);
                let pulse = 1.0 + 0.10 * sin(t * 5.0);
                let gem_col = bright_tint(lerp_color(
                    rgb(72, 255, 178),
                    rgb(212, 255, 240),
                    0.5 + 0.5 * sin(t * 5.0),
                ));
                let sat_col = bright_tint(rgb(112, 255, 212));
                let ang = t * 3.2 + phase;
                let r = 0.42;

                slot.base.set_tint(tex_tint(rgb(138, 255, 204)));
                slot.pillar.set_tint(tex_tint(rgb(132, 242, 210)));
                slot.gem.update(|e| {
                    e.pos([x, y + 1.24 + bob, z])
                        .rot([0.22 * sin(t * 2.2), t * 3.4 + phase, 0.0])
                        .scale_xyz([0.23 * pulse, 0.33 * pulse, 0.23 * pulse])
                        .tint(gem_col);
                });
                slot.sat_a.update(|e| {
                    e.pos([x + cos(ang) * r, y + 1.24 + 0.14 * sin(ang), z + sin(ang) * r])
                        .rot([0.0, -ang * 1.5, 0.0])
                        .tint(sat_col);
                });
                slot.sat_b.update(|e| {
                    e.pos([x - cos(ang) * r, y + 1.24 - 0.14 * sin(ang), z - sin(ang) * r])
                        .rot([0.0, ang * 1.5, 0.0])
                        .tint(sat_col);
                });
            } else {
                let bob = 0.07 * sin(t * 1.8 + phase);
                let ang = t * 1.2 + phase;
                let r = 0.36;
                let sat_col = tex_tint(rgb(156, 212, 246));

                slot.base.set_tint(tex_tint(rgb(168, 198, 228)));
                slot.pillar.set_tint(tex_tint(rgb(144, 178, 214)));
                slot.gem.update(|e| {
                    e.pos([x, y + 1.14 + bob, z])
                        .rot([0.0, t * 1.2 + phase, 0.0])
                        .scale_xyz([0.19, 0.27, 0.19])
                        .tint(bright_tint(rgb(138, 206, 255)));
                });
                slot.sat_a.update(|e| {
                    e.pos([x + cos(ang) * r, y + 1.14, z + sin(ang) * r])
                        .rot([0.0, ang, 0.0])
                        .tint(sat_col);
                });
                slot.sat_b.update(|e| {
                    e.pos([x - cos(ang) * r, y + 1.14, z - sin(ang) * r])
                        .rot([0.0, -ang, 0.0])
                        .tint(sat_col);
                });
            }
        }

        if let Some([x, y, z]) = beam_pos {
            let p = 0.86 + 0.14 * sin(t * 4.4);
            self.active_beam.update(|e| {
                e.visible(true)
                    .pos([x, y + 1.05, z])
                    .rot([0.0, -t * 2.2, 0.0])
                    .scale_xyz([0.09 * p, 0.90, 0.09 * p])
                    .tint(rgba(96, 255, 196, 0x38));
            });
        } else {
            self.active_beam.set_visible(false);
        }
    }
}
