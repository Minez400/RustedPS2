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

#[cfg(target_arch = "mips")]
pub(crate) fn upload_to_gs_vram(
    hdr: &Ps2TexHeader,
    tbp: u16,
    tbw: u8,
    clut_entries: usize,
    cbp: u16,
    clut_staging: &Align16<[u32; 256]>,
    pixels: &[u8],
) {
    use ps2_dma::chain::DmaChainBuilder;
    use ps2_formats::Qword;
    use ps2_gs::tex_regs::{append_vram_upload_chain, VramUploadDesc};
    use ps2_hal::mmio::to_dma_phys_addr;

    let mut dma_buf = Align16::new([Qword::ZERO; 32]);
    let mut chain = DmaChainBuilder::new(dma_buf.get_mut());

    let is_swizzled_psmt8 = hdr.psm == PixelStorageMode::Psmt8 && hdr.swizzled != 0;
    let (dst_psm, dst_tbw, up_w, up_h) = if is_swizzled_psmt8 {
        let w2 = (hdr.width / 2).max(1);
        let h2 = (hdr.height / 2).max(1);
        (PixelStorageMode::Psmct32, w2.div_ceil(64).max(1) as u8, w2, h2)
    } else {
        (hdr.psm, tbw, hdr.width, hdr.height)
    };

    let _ = append_vram_upload_chain(
        &mut chain,
        VramUploadDesc {
            dst_tbp: tbp,
            dst_tbw,
            dst_psm,
            width: up_w,
            height: up_h,
            src_phys_addr: to_dma_phys_addr(pixels.as_ptr() as usize),
            src_qwc: pixels.len().div_ceil(16) as u16,
        },
    );

    if clut_entries > 0 {
        let (cw, ch, qwc) = if clut_entries == 256 { (16, 16, 64) } else { (8, 2, 4) };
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

    if let Ok(final_chain) = chain.finish_end() {
        ps2_dma::sender::hw::send_gif_chain(final_chain);
        ps2_dma::sender::hw::sync_all_graphics_dma();
    }
}
