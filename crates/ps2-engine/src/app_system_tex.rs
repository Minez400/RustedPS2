//! Built-in system VRAM texture upload (`5x7` PT-BR font + cube grid) and `.rpak` hot-reload.

use ps2_formats::{AssetKind, PixelStorageMode};
use ps2_gs::swizzle::log2_pow2;
use ps2_gs::tex_regs::{Tex0Config, TexFunction};

use crate::app::Ps2App;
use crate::asset_loader::lookup_asset_by_hash;
use crate::custom_font::{FontReloadEntry, FontSlotTarget};
use crate::font::{bake_swizzled_font_atlas, FONT_ATLAS_H, FONT_ATLAS_W};
use crate::texture::TextureReloadEntry;
use crate::world_renderer::{generate_default_cube_tile_into, DEFAULT_CUBE_TEX_SIZE};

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

        // Pass 1: bake & upload 5x7 font atlas + CLUT using shared staging buffers.
        bake_swizzled_font_atlas(
            self.staging.pixel_staging.get_mut(),
            self.staging.clut_staging.get_mut(),
        );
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
                    src_phys_addr: to_dma_phys_addr(
                        self.staging.pixel_staging.get().as_ptr() as usize,
                    ),
                    src_qwc: ((FONT_ATLAS_W * FONT_ATLAS_H) / 16) as u32,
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
                    src_phys_addr: to_dma_phys_addr(
                        self.staging.clut_staging.get().as_ptr() as usize,
                    ),
                    src_qwc: 64,
                },
            );
            if let Ok(final_chain) = chain.finish_end() {
                ps2_dma::sender::hw::send_gif_chain(final_chain);
                ps2_dma::sender::hw::sync_all_graphics_dma();
            }
        }

        // Pass 2: reuse the same shared staging buffers for the 64x64 default cube tile + CLUT.
        generate_default_cube_tile_into(
            self.staging.pixel_staging.get_mut(),
            &mut self.staging.clut_staging,
        );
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
                    dst_tbp: cube_tex.tbp,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: (DEFAULT_CUBE_TEX_SIZE / 2) as u16,
                    height: (DEFAULT_CUBE_TEX_SIZE / 2) as u16,
                    src_phys_addr: to_dma_phys_addr(
                        self.staging.pixel_staging.get().as_ptr() as usize,
                    ),
                    src_qwc: ((DEFAULT_CUBE_TEX_SIZE * DEFAULT_CUBE_TEX_SIZE) / 16) as u32,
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
                    src_phys_addr: to_dma_phys_addr(
                        self.staging.clut_staging.get().as_ptr() as usize,
                    ),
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
                let _ = self.textures.load_ps2tex_into_slot_ex(
                    entry.slot_idx,
                    Some(entry.generation),
                    entry.hash,
                    bytes,
                    entry.pinned,
                    &mut self.vram,
                    &mut self.staging.clut_staging,
                    Some(self.staging.pixel_staging.get_mut()),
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
                        preserve_gen: Some(fentry.generation),
                        tex_slot_override: Some((fentry.tex_slot_idx, Some(fentry.tex_generation))),
                        hash: fentry.hash,
                        pinned: fentry.pinned,
                    },
                    bytes,
                    &mut self.textures,
                    &mut self.vram,
                    &mut self.staging.clut_staging,
                );
            }
        }
    }
}
