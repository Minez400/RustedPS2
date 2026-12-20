use ps2_cooker::texture::{cook_rgba_to_ps2tex, parse_ps2tex, TextureCookOptions};
use ps2_formats::PixelStorageMode;

#[test]
fn cooks_rgba_image_into_swizzled_psmt8_with_gs_alpha_and_valid_vram_budget() {
    let w = 32u16;
    let h = 32u16;
    let mut rgba = Vec::with_capacity((w as usize) * (h as usize) * 4);
    for y in 0..h {
        for x in 0..w {
            let r = ((x * 8) & 0xFF) as u8;
            let g = ((y * 8) & 0xFF) as u8;
            let b = (((x + y) * 4) & 0xFF) as u8;
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }

    let cooked = cook_rgba_to_ps2tex(
        &rgba,
        w,
        h,
        TextureCookOptions {
            target_psm: PixelStorageMode::Psmt8,
            swizzle: true,
        },
    )
    .expect("cook psmt8");

    assert_eq!(cooked.header.width, 32);
    assert_eq!(cooked.header.height, 32);
    assert_eq!(cooked.header.psm, PixelStorageMode::Psmt8);
    assert_eq!(cooked.header.swizzled, 1);
    assert_eq!(cooked.clut_rgba.len(), 256);
    // GS opaque alpha scales 255 -> 0x80!
    assert!(cooked.clut_rgba.iter().all(|c| c[3] <= 0x80));
    // 32x32 PSMT8 = 1024 bytes = 4 blocks + 256-entry CLUT = 4 blocks => 8 VRAM blocks total (2048 bytes)
    assert_eq!(cooked.vram_blocks_required(), 8);

    let bytes = cooked.to_bytes();
    assert_eq!(bytes.len() % 16, 0, "DMA 16-byte alignment required");
    let decoded = parse_ps2tex(&bytes).expect("round-trip ps2tex");
    assert_eq!(decoded.header, cooked.header);
    assert_eq!(decoded.pixel_data, cooked.pixel_data);
    assert_eq!(decoded.clut_rgba, cooked.clut_rgba);
}

#[test]
fn cooks_psmt4_16_color_clut_packed_two_pixels_per_byte() {
    let w = 32u16;
    let h = 16u16;
    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        px[0] = ((i % 4) * 80) as u8;
        px[1] = (((i / 4) % 4) * 80) as u8;
        px[2] = 128;
        px[3] = 255;
    }

    let cooked = cook_rgba_to_ps2tex(
        &rgba,
        w,
        h,
        TextureCookOptions {
            target_psm: PixelStorageMode::Psmt4,
            swizzle: false,
        },
    )
    .expect("cook psmt4");

    assert_eq!(cooked.clut_rgba.len(), 16);
    // 32x16 at 4bpp = 256 bytes
    assert_eq!(cooked.pixel_data.len(), 256);
}
