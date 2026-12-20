//! PS2 GS hardware `CSM1` CLUT permutation and DMA Path 3 VRAM upload helpers.

#[cfg(target_arch = "mips")]
use ps2_formats::{Align16, PixelStorageMode, Ps2TexHeader};

/// Permutes a linear 256-color CLUT into PlayStation 2 GS `CSM1` hardware layout
/// (`bit3 <-> bit4` swap inside each 32-entry bank).
#[inline]
pub fn csm1_permute_clut_256(src_linear: &[u32; 256], dst_csm1: &mut [u32; 256]) {
    let mut i = 0usize;
    while i < 256 {
        let bit3 = (i >> 3) & 1;
        let bit4 = (i >> 4) & 1;
        let hw = if bit3 != bit4 { i ^ 0x18 } else { i };
        dst_csm1[hw] = src_linear[i];
        i += 1;
    }
}

/// Streams raw pixel bytes through a caller-owned 16-byte-aligned bounce buffer when `pixels` is
/// not 16-byte aligned or its length is not a multiple of 16 bytes (EE DMAC masks `MADR[3:0]`).
#[cfg(target_arch = "mips")]
fn upload_pixels_unaligned_staged(
    dst_tbp: u16,
    dst_tbw: u8,
    dst_psm: PixelStorageMode,
    width: u16,
    height: u16,
    pixels: &[u8],
    bounce: &mut [u8],
) {
    use ps2_dma::chain::DmaChainBuilder;
    use ps2_formats::Qword;
    use ps2_gs::tex_regs::{encode_bitbltbuf, encode_trxdir, encode_trxpos, encode_trxreg};
    use ps2_hal::gif::{GifMode, GifTag};
    use ps2_hal::gs_regs::GsReg;
    use ps2_hal::mmio::to_dma_phys_addr;

    let bounce_cap = bounce.len() & !15;
    if bounce_cap == 0 || ((bounce.as_ptr() as usize) & 0xF) != 0 {
        return;
    }

    let mut hdr_buf = Align16::new([Qword::ZERO; 16]);
    {
        let mut chain = DmaChainBuilder::new(hdr_buf.get_mut());
        let ok = chain.begin_cnt().is_ok()
            && chain.push_qword(GifTag::packed_ad(4, false).as_qword()).is_ok()
            && chain
                .push_qword(Qword::from_u64_pair(
                    encode_bitbltbuf(0, 0, PixelStorageMode::Psmct32, dst_tbp, dst_tbw, dst_psm),
                    GsReg::Bitbltbuf as u64,
                ))
                .is_ok()
            && chain
                .push_qword(Qword::from_u64_pair(
                    encode_trxpos(0, 0, 0, 0, 0),
                    GsReg::Trxpos as u64,
                ))
                .is_ok()
            && chain
                .push_qword(Qword::from_u64_pair(encode_trxreg(width, height), GsReg::Trxreg as u64))
                .is_ok()
            && chain
                .push_qword(Qword::from_u64_pair(encode_trxdir(0), GsReg::Trxdir as u64))
                .is_ok()
            && chain.end_cnt().is_ok();
        if !ok {
            return;
        }
        if let Ok(fin) = chain.finish_end() {
            ps2_dma::sender::hw::send_gif_chain(fin);
            ps2_dma::sender::hw::sync_all_graphics_dma();
        }
    }

    let bounce_phys = to_dma_phys_addr(bounce.as_ptr() as usize);
    let mut off = 0usize;
    while off < pixels.len() {
        let take = (pixels.len() - off).min(bounce_cap);
        let padded = (take + 15) & !15;
        bounce[..take].copy_from_slice(&pixels[off..off + take]);
        if padded > take {
            bounce[take..padded].fill(0);
        }
        let qwc = (padded / 16) as u16;
        let is_last = off + take >= pixels.len();
        let mut chunk_buf = Align16::new([Qword::ZERO; 16]);
        let mut chain = DmaChainBuilder::new(chunk_buf.get_mut());
        let mut ok = chain.begin_cnt().is_ok()
            && chain
                .push_qword(GifTag::new(qwc, false, false, 0, GifMode::Image, 0, 0).as_qword())
                .is_ok()
            && chain.end_cnt().is_ok()
            && chain.push_ref(bounce_phys, qwc, false).is_ok();
        if ok && is_last {
            ok = chain.begin_cnt().is_ok()
                && chain.push_qword(GifTag::packed_ad(1, true).as_qword()).is_ok()
                && chain.push_qword(Qword::from_u64_pair(0, GsReg::Texflush as u64)).is_ok()
                && chain.end_cnt().is_ok();
        }
        if ok {
            if let Ok(fin) = chain.finish_end() {
                ps2_dma::sender::hw::send_gif_chain(fin);
                ps2_dma::sender::hw::sync_all_graphics_dma();
            }
        }
        off += take;
    }
}

#[cfg(target_arch = "mips")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn upload_to_gs_vram(
    hdr: &Ps2TexHeader,
    tbp: u16,
    tbw: u8,
    clut_entries: usize,
    cbp: u16,
    clut_staging: &Align16<[u32; 256]>,
    pixel_bounce: &mut [u8],
    pixels: &[u8],
) {
    use ps2_dma::chain::DmaChainBuilder;
    use ps2_formats::Qword;
    use ps2_gs::tex_regs::{append_vram_upload_chain, VramUploadDesc};
    use ps2_hal::mmio::to_dma_phys_addr;

    if pixels.is_empty() || hdr.width == 0 || hdr.height == 0 {
        return;
    }

    let is_swizzled_psmt8 = hdr.psm == PixelStorageMode::Psmt8 && hdr.swizzled != 0;
    let (dst_psm, dst_tbw, up_w, up_h) = if is_swizzled_psmt8 {
        let w2 = (hdr.width / 2).max(1);
        let h2 = (hdr.height / 2).max(1);
        let swiz_tbw = if hdr.width <= 64 {
            1u8
        } else {
            (tbw / 2).max(w2.div_ceil(64).max(1) as u8)
        };
        (PixelStorageMode::Psmct32, swiz_tbw, w2, h2)
    } else {
        (hdr.psm, tbw, hdr.width, hdr.height)
    };

    let pixels_aligned = ((pixels.as_ptr() as usize) & 0xF) == 0 && (pixels.len() & 0xF) == 0;
    let mut dma_buf = Align16::new([Qword::ZERO; 64]);
    let mut chain = DmaChainBuilder::new(dma_buf.get_mut());

    if pixels_aligned {
        let _ = append_vram_upload_chain(
            &mut chain,
            VramUploadDesc {
                dst_tbp: tbp,
                dst_tbw,
                dst_psm,
                width: up_w,
                height: up_h,
                src_phys_addr: to_dma_phys_addr(pixels.as_ptr() as usize),
                src_qwc: (pixels.len() / 16) as u32,
            },
        );
    } else {
        upload_pixels_unaligned_staged(tbp, dst_tbw, dst_psm, up_w, up_h, pixels, pixel_bounce);
    }

    if clut_entries > 0 {
        let (cw, ch, qwc) = if clut_entries == 256 {
            (16, 16, 64)
        } else {
            (8, 2, 4)
        };
        let _ = append_vram_upload_chain(
            &mut chain,
            VramUploadDesc {
                dst_tbp: cbp,
                dst_tbw: 1,
                dst_psm: PixelStorageMode::Psmct32,
                width: cw,
                height: ch,
                src_phys_addr: to_dma_phys_addr(clut_staging.get().as_ptr() as usize),
                src_qwc: qwc,
            },
        );
    }

    // `append_vram_upload_chain` already terminates with `TEXFLUSH`, so a single sync suffices.
    if chain.qword_len() > 0 {
        if let Ok(final_chain) = chain.finish_end() {
            ps2_dma::sender::hw::send_gif_chain(final_chain);
            ps2_dma::sender::hw::sync_all_graphics_dma();
        }
    }
}

/// Streams a CPU pixel buffer (`PSMCT32` or `PSMCT16`) into GS VRAM via DMA Path 3.
#[cfg(target_arch = "mips")]
pub(crate) fn upload_region_to_gs_vram(
    tbp: u16,
    tbw: u8,
    psm: PixelStorageMode,
    width: u16,
    height: u16,
    pixels: &[u8],
    pixel_bounce: Option<&mut [u8]>,
) {
    use ps2_dma::chain::DmaChainBuilder;
    use ps2_formats::Qword;
    use ps2_gs::tex_regs::{append_vram_upload_chain, VramUploadDesc};
    use ps2_hal::mmio::to_dma_phys_addr;

    if pixels.is_empty() || width == 0 || height == 0 {
        return;
    }

    if ((pixels.as_ptr() as usize) & 0xF) != 0 || (pixels.len() & 0xF) != 0 {
        if let Some(bounce) = pixel_bounce {
            upload_pixels_unaligned_staged(tbp, tbw, psm, width, height, pixels, bounce);
        } else {
            let mut stack_bounce = Align16::new([0u8; 1024]);
            upload_pixels_unaligned_staged(
                tbp,
                tbw,
                psm,
                width,
                height,
                pixels,
                stack_bounce.get_mut(),
            );
        }
        return;
    }

    let mut dma_buf = Align16::new([Qword::ZERO; 64]);
    let mut chain = DmaChainBuilder::new(dma_buf.get_mut());
    if append_vram_upload_chain(
        &mut chain,
        VramUploadDesc {
            dst_tbp: tbp,
            dst_tbw: tbw,
            dst_psm: psm,
            width,
            height,
            src_phys_addr: to_dma_phys_addr(pixels.as_ptr() as usize),
            src_qwc: (pixels.len() / 16) as u32,
        },
    )
    .is_err()
    {
        return;
    }

    // `send_gif_chain` already calls `flush_cache(WritebackDcache)` before starting DMAC Ch2.
    if let Ok(final_chain) = chain.finish_end() {
        ps2_dma::sender::hw::send_gif_chain(final_chain);
        ps2_dma::sender::hw::sync_all_graphics_dma();
    }
}
