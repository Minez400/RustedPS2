//! Embedded compact RustedPS2 boot splash logo (`256x256` PackBits-RLE `PSMT4`/`PSMT8`) and `.ini`-gated splash runner.

use ps2_formats::{PixelStorageMode, Rgba32};
use ps2_gs::swizzle::log2_pow2;
use ps2_gs::tex_regs::{
    encode_alpha, encode_clamp, encode_tex1, AlphaConfig, ClampMode, Tex0Config, TexFilter,
    TexFunction,
};
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_xyz2, GsPrimConfig, GsPrimType, GsReg, GsTestConfig,
};
use ps2_hal::timer::FpsCounter;
use ps2_io::pad::PadButtons;

use crate::app::Ps2App;
use crate::boot_ini::{probe_boot_ini, BootIniConfig};
pub use crate::boot_logo_codec::{decode_boot_logo_rplg, RleStripDecoder, RplgHeader};
use crate::ui::{encode_uv_fixed4, Rect};
use crate::utils2d::smoothstep;

/// Compact pre-quantized RustedPS2 boot logo (`"RPLG"` header + CLUT + PackBits RLE `PSMT4`/`PSMT8` pixels).
pub const BOOT_LOGO_RPLG: &[u8] = include_bytes!("../assets/rustedps2_boot_logo.bin");

#[cfg(target_arch = "mips")]
fn upload_rle_logo_to_vram(
    rplg: &[u8],
    hdr: RplgHeader,
    tbp: u16,
    tbw: u8,
    cbp: u16,
) -> bool {
    use crate::texture_dma::csm1_permute_clut_256;
    use ps2_dma::chain::DmaChainBuilder;
    use ps2_formats::{Align16, Qword};
    use ps2_gs::tex_regs::{
        append_vram_upload_chain, encode_bitbltbuf, encode_trxdir, encode_trxpos, encode_trxreg,
        VramUploadDesc,
    };
    use ps2_hal::gif::{GifMode, GifTag};
    use ps2_hal::gs_regs::GsReg;
    use ps2_hal::mmio::to_dma_phys_addr;

    let clut_entries = hdr.clut_entries();
    let data_off = hdr.header_and_clut_size();
    let psm = hdr.psm();
    let row_bytes = hdr.row_bytes();

    let mut linear_clut = [0u32; 256];
    let mut clut_staging = Align16::new([0u32; 256]);
    let raw_clut = &rplg[RplgHeader::HEADER_SIZE..data_off];
    for i in 0..clut_entries {
        let b = i * 4;
        linear_clut[i] =
            u32::from_le_bytes([raw_clut[b], raw_clut[b + 1], raw_clut[b + 2], raw_clut[b + 3]]);
    }
    if clut_entries == 256 {
        csm1_permute_clut_256(&linear_clut, clut_staging.get_mut());
    } else {
        clut_staging.get_mut()[..16].copy_from_slice(&linear_clut[..16]);
    }

    // Stream horizontal strips as self-contained Host->Local GS transactions closed with EOP=1 + TEXFLUSH
    // so neither real GS hardware nor PCSX2 Vulkan/SW renderers ever observe an unterminated PATH3 IMAGE state.
    let mut strip = Align16::new([0u8; 4096]);
    let mut dec = RleStripDecoder::new(&rplg[data_off..]);
    let strip_h = (strip.get().len() / row_bytes.max(1)).max(1) as u16;
    let mut chain_buf = Align16::new([Qword::ZERO; 16]);
    let strip_phys = to_dma_phys_addr(strip.get().as_ptr() as usize);

    let mut y = 0u16;
    while y < hdr.height {
        let rows = (hdr.height - y).min(strip_h);
        let want = row_bytes * usize::from(rows);
        if want > strip.get().len() || !dec.fill(&mut strip.get_mut()[..want]) {
            return false;
        }
        let padded = (want + 15) & !15;
        if padded > want {
            strip.get_mut()[want..padded].fill(0);
        }
        let qwc = (padded / 16) as u16;
        let mut chain = DmaChainBuilder::new(chain_buf.get_mut());
        let ok = chain.begin_cnt().is_ok()
            && chain.push_qword(GifTag::packed_ad(4, false).as_qword()).is_ok()
            && chain
                .push_qword(Qword::from_u64_pair(
                    encode_bitbltbuf(0, 0, PixelStorageMode::Psmct32, tbp, tbw, psm),
                    GsReg::Bitbltbuf as u64,
                ))
                .is_ok()
            && chain
                .push_qword(Qword::from_u64_pair(encode_trxpos(0, 0, 0, y, 0), GsReg::Trxpos as u64))
                .is_ok()
            && chain
                .push_qword(Qword::from_u64_pair(
                    encode_trxreg(hdr.width, rows),
                    GsReg::Trxreg as u64,
                ))
                .is_ok()
            && chain
                .push_qword(Qword::from_u64_pair(encode_trxdir(0), GsReg::Trxdir as u64))
                .is_ok()
            && chain.end_cnt().is_ok()
            && chain.begin_cnt().is_ok()
            && chain
                .push_qword(GifTag::new(qwc, false, false, 0, GifMode::Image, 0, 0).as_qword())
                .is_ok()
            && chain.end_cnt().is_ok()
            && chain.push_ref(strip_phys, qwc, false).is_ok()
            && chain.begin_cnt().is_ok()
            && chain.push_qword(GifTag::packed_ad(1, true).as_qword()).is_ok()
            && chain
                .push_qword(Qword::from_u64_pair(0, GsReg::Texflush as u64))
                .is_ok()
            && chain.end_cnt().is_ok();
        if !ok {
            return false;
        }
        let Ok(fin) = chain.finish_end() else {
            return false;
        };
        ps2_dma::sender::hw::send_gif_chain(fin);
        ps2_dma::sender::hw::sync_all_graphics_dma();
        y = y.saturating_add(rows);
    }

    // Upload 16-color linear (8x2) or 256-color CSM1 (16x16) CLUT and issue TEXFLUSH (EOP=1).
    let (cw, ch, clut_qwc) = if clut_entries == 256 {
        (16, 16, 64)
    } else {
        (8, 2, 4)
    };
    let mut clut_chain_buf = Align16::new([Qword::ZERO; 16]);
    let mut clut_chain = DmaChainBuilder::new(clut_chain_buf.get_mut());
    if append_vram_upload_chain(
        &mut clut_chain,
        VramUploadDesc {
            dst_tbp: cbp,
            dst_tbw: 1,
            dst_psm: PixelStorageMode::Psmct32,
            width: cw,
            height: ch,
            src_phys_addr: to_dma_phys_addr(clut_staging.get().as_ptr() as usize),
            src_qwc: clut_qwc,
        },
    )
    .is_err()
    {
        return false;
    }
    let Ok(fin) = clut_chain.finish_end() else {
        return false;
    };
    ps2_dma::sender::hw::send_gif_chain(fin);
    ps2_dma::sender::hw::sync_all_graphics_dma();
    true
}

/// Combines compile-time / `AppConfig` setting and runtime `.ini` override (`rustedps2.ini`).
#[inline]
pub fn resolve_should_show_boot_logo(ini: BootIniConfig, app_override: Option<bool>) -> bool {
    if ini.has_show_logo_override {
        ini.show_logo
    } else {
        app_override.unwrap_or(true)
    }
}

impl Ps2App {
    /// Displays the RustedPS2 startup logo splash unless disabled by `rustedps2.ini` or `AppConfig`.
    /// Temporarily borrows ~32 KB of GS VRAM (`PSMT4`) and restores the allocator cursor upon
    /// completion so zero user VRAM is consumed afterwards.
    pub fn run_boot_logo_splash(&mut self, app_boot_logo_override: Option<bool>) {
        let ini = probe_boot_ini(self.rpak_bytes);
        if !resolve_should_show_boot_logo(ini, app_boot_logo_override) {
            return;
        }
        let Some(hdr) = RplgHeader::parse(BOOT_LOGO_RPLG) else {
            return;
        };
        let Some(tw) = log2_pow2(hdr.width) else {
            return;
        };
        let Some(th) = log2_pow2(hdr.height) else {
            return;
        };

        let psm = hdr.psm();
        let clut_entries = hdr.clut_entries() as u16;
        let saved_vram_cursor = self.vram.cursor_blocks();
        // Prefer page-aligned TBP (multiple of 32 blocks) like built-in system textures; fall back if tight.
        let _ = self.vram.align_to_page();
        let alloc_pair = self
            .vram
            .alloc_texture(hdr.width, hdr.height, psm)
            .and_then(|tex| {
                self.vram
                    .alloc_clut(clut_entries, PixelStorageMode::Psmct32)
                    .map(|clut| (tex, clut))
            });
        let (tex_alloc, clut_alloc) = match alloc_pair {
            Some(pair) => pair,
            None => {
                self.vram.restore_cursor(saved_vram_cursor);
                let Some(tex) = self.vram.alloc_texture(hdr.width, hdr.height, psm) else {
                    return;
                };
                let Some(clut) = self.vram.alloc_clut(clut_entries, PixelStorageMode::Psmct32) else {
                    self.vram.restore_cursor(saved_vram_cursor);
                    return;
                };
                (tex, clut)
            }
        };

        #[cfg(target_arch = "mips")]
        {
            if !upload_rle_logo_to_vram(
                BOOT_LOGO_RPLG,
                hdr,
                tex_alloc.tbp,
                tex_alloc.tbw,
                clut_alloc.tbp,
            ) {
                self.vram.restore_cursor(saved_vram_cursor);
                return;
            }
        }

        // Decal mode outputs exact CLUT RGB without RGBAQ modulation or alpha cutout risk.
        let tex0 = Tex0Config {
            tbp0: tex_alloc.tbp,
            tbw: tex_alloc.tbw,
            psm,
            tw,
            th,
            use_alpha: false,
            tfx: TexFunction::Decal,
            cbp: clut_alloc.tbp,
            cpsm: PixelStorageMode::Psmct32,
            csm2: false,
            csa: 0,
            cld: 1,
        }
        .encode();

        let saved_clear = self.world.clear_color;
        self.world.clear_color = Rgba32::new(hdr.bg_r, hdr.bg_g, hdr.bg_b, 0x80);

        let hz = self.resolution.target_hz();
        let total_frames = ((ini.logo_duration_secs * hz) + 0.5).max(12.0) as u32;
        let fade_in_frames = (hz * 0.28).max(4.0);
        let fade_out_frames = (hz * 0.35).max(4.0);
        let skip_guard = (hz * 0.25) as u32;
        let (sw, sh) = self.resolution.dimensions();
        let sw_f = f32::from(sw);
        let sh_f = f32::from(sh);
        let base_size = (sh_f * 0.56).clamp(128.0, 256.0);
        let u0 = 8u16;
        let v0 = 8u16;
        let u1 = (hdr.width << 4).saturating_sub(8);
        let v1 = (hdr.height << 4).saturating_sub(8);
        let sprite_prim = GsPrimConfig {
            textured: true,
            use_uv: true,
            alpha_blend: false,
            ..GsPrimConfig::flat(GsPrimType::Sprite)
        }
        .encode();

        for frame in 0..total_frames {
            self.begin_frame();
            if frame >= skip_guard
                && (self.pad0.just_pressed(PadButtons::CROSS)
                    || self.pad0.just_pressed(PadButtons::START))
            {
                self.end_frame();
                break;
            }

            let fade_in = smoothstep(((frame as f32) / fade_in_frames).clamp(0.0, 1.0));
            let rem = (total_frames - 1 - frame) as f32;
            let fade_out = smoothstep((rem / fade_out_frames).clamp(0.0, 1.0));
            let vis = fade_in.min(fade_out);
            let draw_sz = base_size * (1.03 - 0.03 * fade_in);
            let lx = (sw_f - draw_sz) * 0.5;
            let ly = (sh_f - draw_sz) * 0.5;

            self.ensure_overlay();
            let _ = self.pkt.push_ad(GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode());
            let _ = self.pkt.push_ad(GsReg::Tex0_1, tex0);
            let _ = self.pkt.push_ad(GsReg::Tex1_1, encode_tex1(TexFilter::Linear));
            let _ = self
                .pkt
                .push_ad(GsReg::Clamp1, encode_clamp(ClampMode::Clamp, ClampMode::Clamp));
            let _ = self.pkt.push_ad(GsReg::Prim, sprite_prim);
            let _ = self
                .pkt
                .push_ad(GsReg::Rgbaq, Rgba32::new(128, 128, 128, 0x80).to_gs_rgbaq(1.0));
            let _ = self.pkt.push_ad(GsReg::Uv, encode_uv_fixed4(u0, v0));
            let _ = self.pkt.push_ad(
                GsReg::Xyz2,
                encode_xyz2(
                    coord_to_gs_fixed4(lx, self.ui.origin_x),
                    coord_to_gs_fixed4(ly, self.ui.origin_y),
                    0,
                ),
            );
            let _ = self.pkt.push_ad(GsReg::Uv, encode_uv_fixed4(u1, v1));
            let _ = self.pkt.push_ad(
                GsReg::Xyz2,
                encode_xyz2(
                    coord_to_gs_fixed4(lx + draw_sz, self.ui.origin_x),
                    coord_to_gs_fixed4(ly + draw_sz, self.ui.origin_y),
                    0,
                ),
            );
            let _ = self.pkt.push_ad(GsReg::Tex1_1, encode_tex1(TexFilter::Nearest));
            let _ = self
                .pkt
                .push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));

            let dark_a = (((1.0 - vis) * 128.0) + 0.5).clamp(0.0, 128.0) as u8;
            if dark_a > 0 {
                self.ui.draw_rect(
                    &mut self.pkt,
                    Rect::new(0.0, 0.0, sw_f, sh_f),
                    Rgba32::new(0, 0, 0, dark_a),
                );
            }
            self.end_frame();
        }

        // Restore clear color, reset FPS counter, and free temporary splash VRAM so game gets 100% user VRAM.
        self.world.clear_color = saved_clear;
        self.vram.restore_cursor(saved_vram_cursor);
        self.fps = FpsCounter::start_hardware();
    }
}
