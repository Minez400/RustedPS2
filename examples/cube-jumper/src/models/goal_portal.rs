//! Altar Monumental da Meta (pedestal duplo escalonado, 2 pilares em arco, gema solar e 3 cristais orbitais).

use ps2::prelude::*;

use crate::assets::GameAssets;
use crate::levels::PlatformKind;
use crate::lighting::{bright_tint, tex_tint};

use super::spawn_faceted_gem;

pub struct GoalPortalRig {
    core: EntityId,
    pedestal_lo: EntityId,
    pedestal_hi: EntityId,
    pillar_l: EntityId,
    pillar_r: EntityId,
    shards: [EntityId; 3],
}

impl GoalPortalRig {
    pub fn init(assets: &GameAssets) -> Self {
        let goal_mat = assets.platform_material(PlatformKind::Solid, true);
        let pillar_mat = assets.monolith_material();
        let crystal_mat = assets.crystal_material();

        let core = spawn_faceted_gem(
            [0.0, 10.0, 0.0],
            0.48,
            crystal_mat,
            bright_tint(rgb(255, 224, 108)),
        );
        let pedestal_lo = Entity::cube([0.0, 9.0, 0.0], 1.0)
            .scale_xyz([0.82, 0.12, 0.82])
            .material(goal_mat)
            .tint(tex_tint(rgb(255, 232, 168)))
            .spawn();
        let pedestal_hi = Entity::cube([0.0, 9.2, 0.0], 1.0)
            .scale_xyz([0.52, 0.11, 0.52])
            .material(goal_mat)
            .tint(tex_tint(rgb(255, 244, 198)))
            .spawn();
        let pillar_l = Entity::cube([0.0, 9.5, 0.0], 1.0)
            .scale_xyz([0.14, 0.86, 0.14])
            .material(pillar_mat)
            .tint(tex_tint(rgb(255, 214, 118)))
            .spawn();
        let pillar_r = Entity::cube([0.0, 9.5, 0.0], 1.0)
            .scale_xyz([0.14, 0.86, 0.14])
            .material(pillar_mat)
            .tint(tex_tint(rgb(255, 214, 118)))
            .spawn();
        let make_shard = || {
            spawn_faceted_gem(
                [0.0, 10.0, 0.0],
                0.15,
                crystal_mat,
                bright_tint(rgb(255, 238, 138)),
            )
        };

        Self {
            core,
            pedestal_lo,
            pedestal_hi,
            pillar_l,
            pillar_r,
            shards: [make_shard(), make_shard(), make_shard()],
        }
    }

    pub fn update(&self, t: f32, gp: [f32; 3]) {
        let gbob = 0.18 * sin(t * 2.4);
        let gscale = 0.48 + 0.05 * sin(t * 4.2);
        let gcol = bright_tint(lerp_color(
            rgb(255, 212, 84),
            rgb(255, 252, 212),
            0.5 + 0.5 * sin(t * 4.5),
        ));
        self.core.update(|e| {
            e.pos([gp[0], gp[1] + gbob, gp[2]])
                .rot([t * 0.9, t * 2.1, t * 0.5])
                .scale_xyz([gscale, gscale * 1.38, gscale])
                .tint(gcol);
        });
        self.pedestal_lo.update(|e| {
            e.pos([gp[0], gp[1] - 1.14, gp[2]]).rot([0.0, t * 0.35, 0.0]);
        });
        self.pedestal_hi.update(|e| {
            e.pos([gp[0], gp[1] - 0.94, gp[2]]).rot([0.0, -t * 0.75 + 0.785, 0.0]);
        });
        self.pillar_l.update(|e| {
            e.pos([gp[0] - 1.08, gp[1] - 0.38, gp[2]])
                .rot([0.0, 0.0, -0.18]);
        });
        self.pillar_r.update(|e| {
            e.pos([gp[0] + 1.08, gp[1] - 0.38, gp[2]])
                .rot([0.0, 0.0, 0.18]);
        });

        // 3 cristais dourados orbitando o nucleo solar em fases de 120 graus
        for (i, shard) in self.shards.iter().enumerate() {
            let ang = t * 1.85 + (i as f32) * (core::f32::consts::TAU / 3.0);
            let r = 0.92;
            let sy = gp[1] + gbob * 0.6 + 0.24 * sin(ang * 1.5);
            shard.update(|e| {
                e.pos([gp[0] + cos(ang) * r, sy, gp[2] + sin(ang) * r])
                    .rot([0.3, -ang * 2.0, 0.25]);
            });
        }
    }
}
