//! System VRAM asset upload, `.rpak` auto-reload, audio, 3D `.ps2mesh`, textures & sprites.

use ps2_formats::{fnv1a_64, AssetKind, PixelStorageMode, Rgba32};
use ps2_gs::swizzle::log2_pow2;
use ps2_gs::tex_regs::{Tex0Config, TexFunction};
use ps2_vu::math::{Mat4, Vec4};

use crate::app::Ps2App;
use crate::asset_loader::lookup_asset_by_hash;
use crate::audio::{AudioError, SoundHandle};
use crate::custom_font::{FontReloadEntry, FontSlotTarget};
use crate::font::{bake_swizzled_font_atlas, FONT_ATLAS_H, FONT_ATLAS_W};
use crate::layers::LayerCmd;
use crate::mesh_loader::{
    emit_ps2mesh, MeshError, MeshHandle, MeshMetadata, MeshRenderTarget,
};
use crate::sprite::{emit_nine_slice, emit_sprite_quad, NineSliceRect, SpriteParams};
use crate::texture::{TextureError, TextureHandle, TextureInfo, TextureReloadEntry};
use crate::world_renderer::{generate_default_cube_tile, DEFAULT_CUBE_TEX_SIZE};

impl Ps2App {
    pub(crate) fn upload_builtin_system_textures(&mut self) {
        let font_tex = self
            .vram
            .alloc_texture(FONT_ATLAS_W as u16, FONT_ATLAS_H as u16, PixelStorageMode::Psmt8)
            .expect("system font tex fits in VRAM");
        let cube_tex = self
            .vram
            .alloc_texture(
                DEFAULT_CUBE_TEX_SIZE as u16,
                DEFAULT_CUBE_TEX_SIZE as u16,
                PixelStorageMode::Psmt8,
            )
            .expect("default cube tex fits in VRAM");
        let font_clut = self
            .vram
            .alloc_clut(256, PixelStorageMode::Psmct32)
            .expect("system font clut fits");
        let cube_clut = self
            .vram
            .alloc_clut(256, PixelStorageMode::Psmct32)
            .expect("default cube clut fits");

        self.font_tex0 = Tex0Config {
            tbp0: font_tex.tbp,
            tbw: font_tex.tbw,
            psm: PixelStorageMode::Psmt8,
            tw: log2_pow2(FONT_ATLAS_W as u16).unwrap_or(7),
            th: log2_pow2(FONT_ATLAS_H as u16).unwrap_or(6),
            use_alpha: true,
            tfx: TexFunction::Modulate,
            cbp: font_clut.tbp,
            cpsm: PixelStorageMode::Psmct32,
            csm2: false,
            csa: 0,
            cld: 1,
        }
        .encode();

        self.default_cube_tex0 = Tex0Config {
            tbp0: cube_tex.tbp,
            tbw: cube_tex.tbw,
            psm: PixelStorageMode::Psmt8,
            tw: log2_pow2(DEFAULT_CUBE_TEX_SIZE as u16).unwrap_or(6),
            th: log2_pow2(DEFAULT_CUBE_TEX_SIZE as u16).unwrap_or(6),
            use_alpha: false,
            tfx: TexFunction::Modulate,
            cbp: cube_clut.tbp,
            cpsm: PixelStorageMode::Psmct32,
            csm2: false,
            csa: 0,
            cld: 1,
        }
        .encode();

        self.vram.pin_current_watermark();
        self.textures.set_fallback(
            self.default_cube_tex0,
            DEFAULT_CUBE_TEX_SIZE as u16,
            DEFAULT_CUBE_TEX_SIZE as u16,
        );

        bake_swizzled_font_atlas(
            self.staging.font_swizzled.get_mut(),
            self.staging.font_clut.get_mut(),
        );
        generate_default_cube_tile(&mut self.staging.cube_swizzled, &mut self.staging.cube_clut);

        #[cfg(target_arch = "mips")]
        {
            use ps2_dma::chain::DmaChainBuilder;
            use ps2_gs::tex_regs::{append_vram_upload_chain, VramUploadDesc};
            use ps2_hal::mmio::to_dma_phys_addr;

            let upload_buf = self.staging.dma_upload.get_mut();
            let mut chain = DmaChainBuilder::new(upload_buf);
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: font_tex.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: (FONT_ATLAS_W / 2) as u16,
                    height: (FONT_ATLAS_H / 2) as u16,
                    src_phys_addr: to_dma_phys_addr(self.staging.font_swizzled.get().as_ptr() as usize),
                    src_qwc: ((FONT_ATLAS_W * FONT_ATLAS_H) / 16) as u16,
                },
            );
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: font_clut.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: 16,
                    height: 16,
                    src_phys_addr: to_dma_phys_addr(self.staging.font_clut.get().as_ptr() as usize),
                    src_qwc: 64,
                },
            );
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: cube_tex.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: (DEFAULT_CUBE_TEX_SIZE / 2) as u16,
                    height: (DEFAULT_CUBE_TEX_SIZE / 2) as u16,
                    src_phys_addr: to_dma_phys_addr(self.staging.cube_swizzled.get().as_ptr() as usize),
                    src_qwc: ((DEFAULT_CUBE_TEX_SIZE * DEFAULT_CUBE_TEX_SIZE) / 16) as u16,
                },
            );
            let _ = append_vram_upload_chain(
                &mut chain,
                VramUploadDesc {
                    dst_tbp: cube_clut.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: 16,
                    height: 16,
                    src_phys_addr: to_dma_phys_addr(self.staging.cube_clut.get().as_ptr() as usize),
                    src_qwc: 64,
                },
            );
            if let Ok(final_chain) = chain.finish_end() {
                ps2_dma::sender::hw::send_gif_chain(final_chain);
                ps2_dma::sender::hw::sync_all_graphics_dma();
            }
        }
    }

    pub(crate) fn reload_rpak_assets(
        &mut self,
        tex_snap: &[TextureReloadEntry],
        font_snap: &[FontReloadEntry],
    ) {
        let Some(rpak) = self.rpak_bytes else {
            return;
        };
        for entry in tex_snap {
            if font_snap.iter().any(|f| f.tex_slot_idx == entry.slot_idx) {
                continue;
            }
            if let Ok((bytes, _)) =
                lookup_asset_by_hash(Some(rpak), entry.hash, Some(AssetKind::Texture))
            {
                let _ = self.textures.load_ps2tex_into_slot(
                    entry.slot_idx,
                    entry.hash,
                    bytes,
                    entry.pinned,
                    &mut self.vram,
                    &mut self.staging.cube_clut,
                );
            }
        }
        for fentry in font_snap {
            if let Ok((bytes, _)) =
                lookup_asset_by_hash(Some(rpak), fentry.hash, Some(AssetKind::Font))
            {
                let _ = self.fonts.load_ps2font_into_slots(
                    FontSlotTarget {
                        slot_idx: fentry.slot_idx,
                        tex_slot_override: Some(fentry.tex_slot_idx),
                        hash: fentry.hash,
                        pinned: fentry.pinned,
                    },
                    bytes,
                    &mut self.textures,
                    &mut self.vram,
                    &mut self.staging.cube_clut,
                );
            }
        }
    }

    /// Loads a `.vag` sound effect from mounted `.rpak` into the 2 MB SPU2 RAM pool.
    pub fn load_sound(&mut self, name: &str) -> Result<SoundHandle, AudioError> {
        let hash = fnv1a_64(name);
        let (bytes, _) = lookup_asset_by_hash(self.rpak_bytes, hash, Some(AssetKind::AudioVag))
            .map_err(|_| AudioError::NotFound)?;
        self.sounds.load_vag_bytes(hash, bytes, &mut self.spu2)
    }

    #[inline]
    pub fn play_sound(&mut self, handle: SoundHandle, gain: f32, pan: f32) -> bool {
        self.sounds.trigger(handle, &mut self.spu2, gain, pan)
    }

    /// Validates and registers a `.ps2mesh` 3D model from mounted `.rpak`.
    pub fn load_mesh(&mut self, name: &str) -> Result<MeshHandle, MeshError> {
        let hash = fnv1a_64(name);
        let (bytes, _) = lookup_asset_by_hash(self.rpak_bytes, hash, Some(AssetKind::Mesh))
            .map_err(|_| MeshError::NotFound)?;
        self.meshes.register_mesh(hash, bytes)
    }

    #[inline]
    pub fn mesh_metadata(&self, handle: MeshHandle) -> Option<MeshMetadata> {
        self.meshes.metadata(handle)
    }

    /// Renders a loaded `.ps2mesh` with transform `(pos, rot_euler, scale)` using `default_cube_tex0` or custom texture.
    pub fn draw_mesh(&mut self, handle: MeshHandle, pos: [f32; 3], rot: [f32; 3], scale: f32) {
        self.draw_mesh_with_tex(handle, None, pos, rot, scale, Rgba32::WHITE);
    }

    pub fn draw_mesh_with_tex(
        &mut self,
        handle: MeshHandle,
        tex: Option<TextureHandle>,
        pos: [f32; 3],
        rot: [f32; 3],
        scale: f32,
        tint: Rgba32,
    ) {
        if self.layers_enabled {
            let layer = self.layers.active_layer();
            self.layers.push(
                layer,
                LayerCmd::Mesh {
                    handle,
                    tex,
                    pos,
                    rot,
                    scale,
                    tint,
                },
            );
            return;
        }
        if !self.layers.is_visible(self.layers.active_layer()) {
            return;
        }
        self.emit_mesh_immediate(handle, tex, pos, rot, scale, tint);
    }

    pub(crate) fn emit_mesh_immediate(
        &mut self,
        handle: MeshHandle,
        tex: Option<TextureHandle>,
        pos: [f32; 3],
        rot: [f32; 3],
        scale: f32,
        tint: Rgba32,
    ) {
        let Some(hash) = self.meshes.hash_for(handle) else {
            return;
        };
        let Ok((mesh_bytes, _)) = lookup_asset_by_hash(self.rpak_bytes, hash, Some(AssetKind::Mesh))
        else {
            return;
        };
        let tex0 = tex
            .map(|h| self.textures.resolve_or_fallback(h).tex0)
            .unwrap_or(self.default_cube_tex0);
        let s = scale.max(0.001);
        let scale_mat = Mat4 {
            cols: [
                Vec4::new(s, 0.0, 0.0, 0.0),
                Vec4::new(0.0, s, 0.0, 0.0),
                Vec4::new(0.0, 0.0, s, 0.0),
                Vec4::new(0.0, 0.0, 0.0, 1.0),
            ],
        };
        let r = Mat4::rotation_y(rot[1])
            .mul_mat4(&Mat4::rotation_x(rot[0]))
            .mul_mat4(&Mat4::rotation_z(rot[2]));
        let model = Mat4::translation(pos[0], pos[1], pos[2])
            .mul_mat4(&r)
            .mul_mat4(&scale_mat);
        let (w, h) = self.resolution.dimensions();
        self.overlay_started = false;
        let _ = emit_ps2mesh(
            &mut self.pkt,
            mesh_bytes,
            &MeshRenderTarget {
                cam: &self.camera,
                lights: &self.world.lights,
                ui: &self.ui,
                screen_w: w as f32,
                screen_h: h as f32,
                tex0,
                model,
                tint,
            },
            Self::flush_gif_if_needed,
        );
    }

    /// Loads a pre-cooked `.ps2tex` image by virtual path (e.g. `"logo.png"`) from mounted `.rpak`.
    pub fn load_texture(&mut self, name: &str) -> Result<TextureHandle, TextureError> {
        let hash = fnv1a_64(name);
        if let Some(existing) = self.textures.find_by_hash(hash) {
            return Ok(existing);
        }
        let (bytes, _) = lookup_asset_by_hash(self.rpak_bytes, hash, Some(AssetKind::Texture))
            .map_err(|_| TextureError::NotFound)?;
        self.textures.load_ps2tex_by_hash(
            hash,
            bytes,
            false,
            &mut self.vram,
            &mut self.staging.cube_clut,
        )
    }

    pub fn load_texture_bytes(&mut self, name: &str, ps2tex_bytes: &[u8]) -> Result<TextureHandle, TextureError> {
        self.textures.load_ps2tex_bytes(
            name,
            ps2tex_bytes,
            false,
            &mut self.vram,
            &mut self.staging.cube_clut,
        )
    }

    pub fn load_texture_pinned(&mut self, name: &str, ps2tex_bytes: &[u8]) -> Result<TextureHandle, TextureError> {
        self.textures.load_ps2tex_bytes(
            name,
            ps2tex_bytes,
            true,
            &mut self.vram,
            &mut self.staging.cube_clut,
        )
    }

    #[inline]
    pub fn texture_info(&self, handle: TextureHandle) -> Option<&TextureInfo> {
        self.textures.get(handle)
    }

    pub fn draw_sprite(&mut self, handle: TextureHandle, x: f32, y: f32) {
        self.draw_sprite_ex(handle, SpriteParams::at(x, y));
    }

    pub fn draw_sprite_ex(&mut self, handle: TextureHandle, params: SpriteParams) {
        if self.layers_enabled {
            let layer = self.layers.active_layer();
            self.layers.push(
                layer,
                LayerCmd::Sprite {
                    tex: handle,
                    params,
                },
            );
            return;
        }
        if !self.layers.is_visible(self.layers.active_layer()) {
            return;
        }
        self.ensure_overlay();
        let info = self.textures.resolve_or_fallback(handle);
        emit_sprite_quad(&mut self.pkt, &self.ui, &info, params);
    }

    pub fn draw_nine_slice(
        &mut self,
        handle: TextureHandle,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        border: f32,
    ) {
        let rect = NineSliceRect {
            x,
            y,
            w,
            h,
            border,
            tint: Rgba32::WHITE,
        };
        if self.layers_enabled {
            let layer = self.layers.active_layer();
            self.layers
                .push(layer, LayerCmd::NineSlice { tex: handle, rect });
            return;
        }
        if !self.layers.is_visible(self.layers.active_layer()) {
            return;
        }
        self.ensure_overlay();
        let info = self.textures.resolve_or_fallback(handle);
        emit_nine_slice(&mut self.pkt, &self.ui, &info, rect);
    }
}
