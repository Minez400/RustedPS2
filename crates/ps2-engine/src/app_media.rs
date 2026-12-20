//! SPU2 `.vag` audio, 3D `.ps2mesh`, `.ps2tex` VRAM textures & 2D sprites / 9-slice frames.

use ps2_formats::{fnv1a_64, AssetKind, PixelStorageMode, Rgba32};
use ps2_gs::tex_regs::{BlendMode, TexFilter};
use ps2_gs::vram::VramError;
use ps2_vu::math::Mat4;
use ps2_vu::trig::tan_f32;

use crate::app::Ps2App;
use crate::asset_loader::{lookup_asset_by_hash, lookup_asset_with_aliases};
use crate::audio::{AudioError, SoundHandle};
use crate::ecs::EntityId;
use crate::layers::LayerCmd;
use crate::mesh_loader::{
    emit_ps2mesh_with_stats, MeshError, MeshHandle, MeshMetadata, MeshRenderTarget,
};
use crate::render_target::RenderTarget;
use crate::sprite::{
    emit_nine_slice_flushed, emit_sprite_quad_cached, NineSliceRect, SpriteParams,
};
use crate::texture::{TextureError, TextureHandle, TextureInfo};

impl Ps2App {
    #[inline]
    pub const fn entity_count(&self) -> usize {
        self.world.alive_count()
    }

    #[inline]
    pub fn entity_id_at(&self, ordinal: usize) -> Option<EntityId> {
        self.world.entity_at_ordinal(ordinal)
    }

    /// Loads a `.vag` sound effect from mounted `.rpak` into the 2 MB SPU2 RAM pool.
    pub fn load_sound(&mut self, name: &str) -> Result<SoundHandle, AudioError> {
        let (hash, bytes, _) =
            lookup_asset_with_aliases(self.rpak_bytes, name, Some(AssetKind::AudioVag))
                .map_err(|_| AudioError::NotFound)?;
        self.sounds.load_vag_bytes(hash, bytes, &mut self.spu2)
    }

    #[inline]
    pub fn play_sound(&mut self, handle: SoundHandle, gain: f32, pan: f32) -> bool {
        self.sounds.trigger(handle, &mut self.spu2, gain, pan)
    }

    #[inline]
    pub fn unload_sound(&mut self, handle: SoundHandle) -> bool {
        self.sounds.unload(handle, &mut self.spu2)
    }

    #[inline]
    pub fn clear_sounds(&mut self) {
        self.sounds.clear_and_release(&mut self.spu2);
    }

    /// Validates and registers a `.ps2mesh` 3D model from mounted `.rpak`.
    pub fn load_mesh(&mut self, name: &str) -> Result<MeshHandle, MeshError> {
        let (hash, bytes, _) =
            lookup_asset_with_aliases(self.rpak_bytes, name, Some(AssetKind::Mesh))
                .map_err(|_| MeshError::NotFound)?;
        let span = self.rpak_bytes.and_then(|rpak| {
            let base = rpak.as_ptr() as usize;
            let ptr = bytes.as_ptr() as usize;
            let off = ptr.checked_sub(base)?;
            if off.checked_add(bytes.len())? <= rpak.len() {
                Some((base, off, bytes.len()))
            } else {
                None
            }
        });
        self.meshes.register_mesh_with_span(hash, bytes, span)
    }

    #[inline]
    pub fn unload_mesh(&mut self, handle: MeshHandle) -> bool {
        self.meshes.unload(handle)
    }

    #[inline]
    pub fn clear_meshes(&mut self) {
        self.meshes.clear();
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
        let mesh_bytes = if let Some((base, off, len)) = self.meshes.cached_rpak_span(handle) {
            if let Some(slice) = self
                .rpak_bytes
                .filter(|rpak| rpak.as_ptr() as usize == base)
                .and_then(|rpak| rpak.get(off..off + len))
            {
                slice
            } else if let Ok((bytes, _)) =
                lookup_asset_by_hash(self.rpak_bytes, hash, Some(AssetKind::Mesh))
            {
                bytes
            } else {
                return;
            }
        } else if let Ok((bytes, _)) =
            lookup_asset_by_hash(self.rpak_bytes, hash, Some(AssetKind::Mesh))
        {
            bytes
        } else {
            return;
        };
        let tex0 = tex
            .map(|h| self.textures.resolve_or_fallback(h).tex0)
            .unwrap_or(self.default_cube_tex0);
        let s = scale.max(0.001);
        let model = Mat4::from_trs_euler(pos, rot, [s, s, s]);
        let (w, h) = self.active_viewport();
        self.prepare_3d_pass();
        let _ = emit_ps2mesh_with_stats(
            &mut self.pkt,
            mesh_bytes,
            &MeshRenderTarget {
                cam: &self.camera,
                lights: &self.world.lights,
                ui: &self.ui,
                screen_w: w as f32,
                screen_h: h as f32,
                tex0,
                zb_psm: self.depth.zb_psm(),
                model,
                tint,
            },
            &mut self.render_stats,
            Self::flush_gif_if_needed,
        );
    }

    /// Loads a pre-cooked `.ps2tex` image by virtual path (e.g. `"logo.png"`) from mounted `.rpak`.
    pub fn load_texture(&mut self, name: &str) -> Result<TextureHandle, TextureError> {
        let fast_hash = fnv1a_64(name);
        if let Some(existing) = self.textures.find_by_hash(fast_hash) {
            return Ok(existing);
        }
        let (resolved_hash, bytes, _) =
            lookup_asset_with_aliases(self.rpak_bytes, name, Some(AssetKind::Texture))
                .map_err(|_| TextureError::NotFound)?;
        if let Some(existing) = self.textures.find_by_hash(resolved_hash) {
            return Ok(existing);
        }
        self.textures.load_ps2tex_by_hash_staged(
            resolved_hash,
            bytes,
            false,
            &mut self.vram,
            &mut self.staging.clut_staging,
            Some(self.staging.pixel_staging.get_mut()),
        )
    }

    pub fn load_texture_bytes(&mut self, name: &str, ps2tex_bytes: &[u8]) -> Result<TextureHandle, TextureError> {
        self.textures.load_ps2tex_by_hash_staged(
            fnv1a_64(name),
            ps2tex_bytes,
            false,
            &mut self.vram,
            &mut self.staging.clut_staging,
            Some(self.staging.pixel_staging.get_mut()),
        )
    }

    pub fn load_texture_pinned(&mut self, name: &str, ps2tex_bytes: &[u8]) -> Result<TextureHandle, TextureError> {
        self.textures.load_ps2tex_by_hash_staged(
            fnv1a_64(name),
            ps2tex_bytes,
            true,
            &mut self.vram,
            &mut self.staging.clut_staging,
            Some(self.staging.pixel_staging.get_mut()),
        )
    }

    #[inline]
    pub fn unload_texture(&mut self, handle: TextureHandle) -> bool {
        self.textures.unload(handle)
    }

    /// Allocates a mutable `PSMCT32` RGBA canvas texture in GS VRAM for dynamic CPU pixel streaming.
    pub fn create_dynamic_rgba_texture(
        &mut self,
        name: &str,
        width: u16,
        height: u16,
    ) -> Result<TextureHandle, TextureError> {
        self.textures
            .alloc_dynamic_rgba(name, width, height, true, &mut self.vram)
    }

    /// Atomically allocates and uploads a dynamic `PSMCT32` RGBA texture (rolls back VRAM on error).
    pub fn create_and_upload_dynamic_rgba_texture(
        &mut self,
        name: &str,
        width: u16,
        height: u16,
        rgba_pixels: &[u8],
    ) -> Result<TextureHandle, TextureError> {
        self.textures.alloc_and_upload_dynamic_rgba(
            name,
            width,
            height,
            true,
            rgba_pixels,
            &mut self.vram,
            Some(self.staging.pixel_staging.get_mut()),
        )
    }

    /// Uploads a `PSMCT32` RGBA slice (`[r, g, b, a_gs]`) to an existing canvas texture.
    #[inline]
    pub fn update_dynamic_rgba_texture(
        &mut self,
        handle: TextureHandle,
        rgba_pixels: &[u8],
    ) -> Result<(), TextureError> {
        self.textures.update_dynamic_rgba_staged(
            handle,
            rgba_pixels,
            Some(self.staging.pixel_staging.get_mut()),
        )
    }

    /// Allocates a mutable `PSMCT16` (RGBA5551) canvas texture in GS VRAM (half the VRAM of `PSMCT32`).
    pub fn create_dynamic_rgb5551_texture(
        &mut self,
        name: &str,
        width: u16,
        height: u16,
    ) -> Result<TextureHandle, TextureError> {
        self.textures
            .alloc_dynamic_rgb5551(name, width, height, true, &mut self.vram)
    }

    /// Uploads a `PSMCT16` (RGBA5551 LE `u16`) slice to an existing canvas texture.
    #[inline]
    pub fn update_dynamic_rgb5551_texture(
        &mut self,
        handle: TextureHandle,
        rgb5551_pixels: &[u8],
    ) -> Result<(), TextureError> {
        self.textures.update_dynamic_rgb5551_staged(
            handle,
            rgb5551_pixels,
            Some(self.staging.pixel_staging.get_mut()),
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
        self.ensure_overlay_base();
        let info = self.textures.resolve_or_fallback(handle);
        emit_sprite_quad_cached(
            &mut self.pkt,
            &self.ui,
            &info,
            params,
            &mut self.sprite_cache,
            Self::flush_gif_if_needed,
        );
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
        emit_nine_slice_flushed(&mut self.pkt, &self.ui, &info, rect, Self::flush_gif_if_needed);
    }

    /// Projects a camera-facing textured billboard quad from 3D world space with Z-buffer occlusion.
    pub fn draw_billboard_3d(
        &mut self,
        handle: TextureHandle,
        world_pos: [f32; 3],
        world_size: [f32; 2],
        tint: Rgba32,
    ) {
        let (w, h) = self.active_viewport();
        let sw = w as f32;
        let sh = h as f32;
        let vp = self.camera.view_projection();
        let clip = vp.mul_vec4(ps2_vu::math::Vec4::point(world_pos[0], world_pos[1], world_pos[2]));
        if clip.w <= 0.05 {
            return;
        }
        let inv_w = 1.0 / clip.w;
        let ndc_x = clip.x * inv_w;
        let ndc_y = clip.y * inv_w;
        let ndc_z = clip.z * inv_w;
        if !(-1.0..=1.0).contains(&ndc_z) {
            return;
        }
        let sx = (ndc_x * 0.5 + 0.5) * sw;
        let sy = (0.5 - ndc_y * 0.5) * sh;
        let half_tan = tan_f32(self.camera.fov_y_rad * 0.5).max(0.05);
        let px_per_unit = (sh * 0.5) / (clip.w * half_tan);
        let draw_w = (world_size[0] * px_per_unit).max(1.0);
        let draw_h = (world_size[1] * px_per_unit).max(1.0);
        // PS2 GS drops single primitives whose screen span exceeds 2048 px.
        if draw_w > 2040.0 || draw_h > 2040.0 {
            return;
        }
        let x0 = sx - draw_w * 0.5;
        let y0 = sy - draw_h * 0.5;
        let x1 = x0 + draw_w;
        let y1 = y0 + draw_h;
        if x1 < 0.0 || x0 > sw || y1 < 0.0 || y0 > sh {
            return;
        }
        let z_max = match self.depth.zb_psm() {
            PixelStorageMode::Psmz16s => 65_535.0f32,
            _ => 16_777_215.0f32,
        };
        let z_val = (((1.0 - (ndc_z * 0.5 + 0.5)).clamp(0.0, 1.0)) * z_max) as u32;
        Self::flush_gif_if_needed(&mut self.pkt);
        self.overlay_started = false;
        self.sprite_cache.reset();
        let info = self.textures.resolve_or_fallback(handle);
        let test = ps2_hal::gs_regs::GsTestConfig {
            alpha_test_enable: true,
            alpha_test_method: 4, // GREATER
            alpha_ref: 0x04,
            alpha_fail_method: 0, // KEEP
            depth_test_enable: true,
            depth_test_method: 2, // GEQUAL
            ..ps2_hal::gs_regs::GsTestConfig::DEPTH_ALWAYS
        };
        let _ = self.pkt.push_ad(
            ps2_hal::gs_regs::GsReg::Zbuf1,
            ps2_hal::gs_regs::encode_zbuf(self.zbp, self.depth.zb_psm(), true),
        );
        let _ = self.pkt.push_ad(ps2_hal::gs_regs::GsReg::Test1, test.encode());
        let _ = self.pkt.push_ad(ps2_hal::gs_regs::GsReg::Tex0_1, info.tex0);
        let _ = self.pkt.push_ad(
            ps2_hal::gs_regs::GsReg::Tex1_1,
            ps2_gs::tex_regs::encode_tex1(TexFilter::Nearest),
        );
        let _ = self.pkt.push_ad(
            ps2_hal::gs_regs::GsReg::Alpha1,
            ps2_gs::tex_regs::encode_alpha(ps2_gs::tex_regs::AlphaConfig::STANDARD_BLEND),
        );
        let prim = ps2_hal::gs_regs::GsPrimConfig {
            textured: true,
            alpha_blend: true,
            use_uv: true,
            ..ps2_hal::gs_regs::GsPrimConfig::flat(ps2_hal::gs_regs::GsPrimType::Sprite)
        };
        let _ = self.pkt.push_ad(ps2_hal::gs_regs::GsReg::Prim, prim.encode());
        let _ = self.pkt.push_ad(ps2_hal::gs_regs::GsReg::Rgbaq, tint.to_tint().to_gs_rgbaq(1.0));
        let _ = self.pkt.push_ad(ps2_hal::gs_regs::GsReg::Uv, crate::ui::encode_uv(0, 0));
        let _ = self.pkt.push_ad(
            ps2_hal::gs_regs::GsReg::Xyz2,
            ps2_hal::gs_regs::encode_xyz2(
                ps2_hal::gs_regs::coord_to_gs_fixed4(x0, self.ui.origin_x),
                ps2_hal::gs_regs::coord_to_gs_fixed4(y0, self.ui.origin_y),
                z_val,
            ),
        );
        let _ = self.pkt.push_ad(
            ps2_hal::gs_regs::GsReg::Uv,
            crate::ui::encode_uv(info.content_w, info.content_h),
        );
        let _ = self.pkt.push_ad(
            ps2_hal::gs_regs::GsReg::Xyz2,
            ps2_hal::gs_regs::encode_xyz2(
                ps2_hal::gs_regs::coord_to_gs_fixed4(x1, self.ui.origin_x),
                ps2_hal::gs_regs::coord_to_gs_fixed4(y1, self.ui.origin_y),
                z_val,
            ),
        );
    }

    /// Allocates an offscreen GS [`RenderTarget`] using the active framebuffer pixel storage format.
    pub fn alloc_render_target(&mut self, width: u16, height: u16) -> Result<RenderTarget, VramError> {
        RenderTarget::alloc_with_epoch(&mut self.vram, width, height, self.db.psm(), self.vram_epoch)
    }

    /// Allocates an offscreen GS [`RenderTarget`] with explicit [`PixelStorageMode`].
    pub fn alloc_render_target_psm(
        &mut self,
        width: u16,
        height: u16,
        psm: PixelStorageMode,
    ) -> Result<RenderTarget, VramError> {
        RenderTarget::alloc_with_epoch(&mut self.vram, width, height, psm, self.vram_epoch)
    }

    /// Binds `target` as the active GS draw target (updating `UiContext`, viewport, and layer queue).
    pub fn bind_render_target(&mut self, target: &RenderTarget) -> bool {
        if target.epoch() != self.vram_epoch || self.rt_depth >= self.rt_stack.len() {
            return false;
        }
        if self.layers_enabled {
            self.flush_layers();
        }
        Self::flush_gif_if_needed(&mut self.pkt);
        self.rt_stack[self.rt_depth] = crate::app::ActiveRtFrame {
            target: Some(*target),
            saved_ui: self.ui,
            saved_layers_enabled: self.layers_enabled,
            saved_aspect: self.camera.aspect,
        };
        self.rt_depth += 1;
        self.layers_enabled = false;
        self.ui = crate::ui::UiContext::new(target.width() as f32, target.height() as f32);
        self.camera.aspect = (target.width() as f32) / (target.height().max(1) as f32);
        self.overlay_started = false;
        self.sprite_cache.reset();
        target.emit_bind(&mut self.pkt);
        true
    }

    /// Restores the parent render target or main display framebuffer, `UiContext`, scissor, and `TEXFLUSH`.
    /// Ignores mismatched out-of-order targets so the RT stack cannot be corrupted.
    pub fn unbind_render_target(&mut self, target: &RenderTarget) {
        if self.rt_depth == 0 || self.rt_stack[self.rt_depth - 1].target != Some(*target) {
            return;
        }
        Self::flush_gif_if_needed(&mut self.pkt);
        self.rt_depth -= 1;
        let frame = self.rt_stack[self.rt_depth];
        self.rt_stack[self.rt_depth] = crate::app::ActiveRtFrame::EMPTY;
        self.ui = frame.saved_ui;
        self.layers_enabled = frame.saved_layers_enabled;
        self.camera.aspect = frame.saved_aspect;
        self.overlay_started = false;
        self.sprite_cache.reset();
        if self.rt_depth > 0 {
            if let Some(parent) = self.rt_stack[self.rt_depth - 1].target {
                parent.emit_bind(&mut self.pkt);
                let _ = self.pkt.push_ad(ps2_hal::gs_regs::GsReg::Texflush, 0);
                return;
            }
        }
        let (w, h) = self.resolution.dimensions();
        target.emit_unbind(
            &mut self.pkt,
            self.db.draw_fbp(),
            self.db.fbw(),
            self.db.psm(),
            w,
            h,
        );
    }

    /// Composites a rendered [`RenderTarget`] onto the active framebuffer with top-left `(x, y)` anchor.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_render_target(
        &mut self,
        target: &RenderTarget,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: Rgba32,
        blend: BlendMode,
    ) {
        if target.epoch() != self.vram_epoch {
            return;
        }
        self.ensure_overlay();
        let info = target.as_texture_info();
        crate::draw2d::Draw2d::emit_transformed_sprite(
            &mut self.pkt,
            &self.ui,
            &info,
            crate::draw2d::TransformedSprite {
                x,
                y,
                w,
                h,
                pivot_x: 0.0,
                pivot_y: 0.0,
                angle_rad: 0.0,
                uv_rect: [0, 0, info.content_w, info.content_h],
                tint,
                filter: TexFilter::Linear,
                blend,
                flip_x: false,
                flip_y: false,
            },
            Self::flush_gif_if_needed,
        );
    }
}
