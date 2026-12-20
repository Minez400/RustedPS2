//! Carregamento e cache das 10 texturas PS2 (`PSMT8` swizzled em `data.rpak`) com fallback seguro.

use ps2::prelude::*;

use crate::levels::PlatformKind;

#[derive(Clone, Copy)]
pub struct GameAssets {
    pub player_cube: Option<TextureHandle>,
    pub plat_stone: Option<TextureHandle>,
    pub plat_crumble: Option<TextureHandle>,
    pub plat_moving: Option<TextureHandle>,
    pub plat_bounce: Option<TextureHandle>,
    pub plat_checkpoint: Option<TextureHandle>,
    pub plat_goal: Option<TextureHandle>,
    pub crystal_facet: Option<TextureHandle>,
    pub monolith_pillar: Option<TextureHandle>,
    pub shadow_blob: Option<TextureHandle>,
    pub loaded_count: u8,
}

impl GameAssets {
    /// Carrega todas as texturas do `data.rpak` embutido para a VRAM do GS.
    /// Se compilado sem `data.rpak`, faz fallback limpo para materiais internos sem panic.
    pub fn load() -> Self {
        let mut count = 0u8;
        let mut grab = |name: &str| -> Option<TextureHandle> {
            match try_load_image(name) {
                Ok(h) => {
                    count = count.saturating_add(1);
                    Some(h)
                }
                Err(_) => None,
            }
        };

        Self {
            player_cube: grab("player_cube.png"),
            plat_stone: grab("plat_stone.png"),
            plat_crumble: grab("plat_crumble.png"),
            plat_moving: grab("plat_moving.png"),
            plat_bounce: grab("plat_bounce.png"),
            plat_checkpoint: grab("plat_checkpoint.png"),
            plat_goal: grab("plat_goal.png"),
            crystal_facet: grab("crystal_facet.png"),
            monolith_pillar: grab("monolith_pillar.png"),
            shadow_blob: grab("shadow_blob.png"),
            loaded_count: count,
        }
    }

    #[inline]
    pub fn player_material(&self) -> Material {
        self.player_cube
            .map_or(Material::DefaultTile, Material::Textured)
    }

    #[inline]
    pub fn platform_material(&self, kind: PlatformKind, is_goal_pad: bool) -> Material {
        if is_goal_pad {
            return self
                .plat_goal
                .map_or(Material::DefaultTile, Material::Textured);
        }
        let tex = match kind {
            PlatformKind::Solid => self.plat_stone,
            PlatformKind::Checkpoint => self.plat_checkpoint,
            PlatformKind::Bounce => self.plat_bounce,
            PlatformKind::Moving => self.plat_moving,
            PlatformKind::Crumble => self.plat_crumble,
        };
        tex.map_or(Material::DefaultTile, Material::Textured)
    }

    #[inline]
    pub fn crystal_material(&self) -> Material {
        self.crystal_facet
            .map_or(Material::Emissive, Material::Textured)
    }

    #[inline]
    pub fn monolith_material(&self) -> Material {
        self.monolith_pillar
            .map_or(Material::Solid, Material::Textured)
    }

    #[inline]
    pub fn shadow_material(&self) -> Material {
        self.shadow_blob
            .map_or(Material::Solid, Material::Textured)
    }
}
