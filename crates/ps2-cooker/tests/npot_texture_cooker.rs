use ps2_cooker::texture::{
    cook_rgba_to_ps2tex_npot, parse_ps2tex, quantize_auto_format, TextureCookOptions,
    TextureTargetFormat,
};
use ps2_formats::{PixelStorageMode, Ps2TexHeader};

#[test]
fn ps2tex_header_preserves_npot_content_dimensions_in_16_bytes() {
    assert_eq!(Ps2TexHeader::SIZE, 16);
    let mut hdr = Ps2TexHeader::new(128, 64, PixelStorageMode::Psmt8, true, 1);
    assert_eq!(hdr.content_dimensions(), (128, 64));

    hdr.set_content_dimensions(100, 60);
    let bytes = hdr.to_le_bytes();
    let decoded = Ps2TexHeader::from_le_bytes(&bytes).expect("parse npot header");
    assert_eq!(decoded.width, 128);
    assert_eq!(decoded.height, 64);
    assert_eq!(decoded.content_dimensions(), (100, 60));
}

#[test]
fn npot_image_cooks_to_pow2_swizzled_psmt4_or_psmt8_with_exact_content_bounds() {
    let w = 100u16;
    let h = 60u16;
    let mut rgba = Vec::with_capacity((w as usize) * (h as usize) * 4);
    for y in 0..h {
        for x in 0..w {
            let color_id = ((x / 20) + (y / 20)) % 4;
            let px = match color_id {
                0 => [255, 0, 0, 255],
                1 => [0, 255, 0, 255],
                2 => [0, 0, 255, 255],
                _ => [255, 255, 0, 255],
            };
            rgba.extend_from_slice(&px);
        }
    }

    assert_eq!(quantize_auto_format(&rgba), PixelStorageMode::Psmt4);

    let cooked = cook_rgba_to_ps2tex_npot(
        &rgba,
        w,
        h,
        TextureCookOptions {
            target_psm: PixelStorageMode::Psmt8,
            swizzle: true,
        },
        TextureTargetFormat::Auto,
    )
    .expect("cook NPOT auto");

    assert_eq!(cooked.header.width, 128);
    assert_eq!(cooked.header.height, 64);
    assert_eq!(cooked.header.content_dimensions(), (100, 60));
    assert_eq!(cooked.header.psm, PixelStorageMode::Psmt4);

    let bytes = cooked.to_bytes();
    let reparsed = parse_ps2tex(&bytes).expect("reparse NPOT");
    assert_eq!(reparsed.header.content_dimensions(), (100, 60));

    // Opaque NPOT image must keep 100% opaque GS alpha (0x80) in every populated CLUT entry.
    let mut opaque_entries = 0usize;
    for entry in &reparsed.clut_rgba {
        if *entry != [0, 0, 0, 0] {
            assert_eq!(entry[3], 0x80, "NPOT padding must not introduce alpha into opaque palette: {entry:?}");
            opaque_entries += 1;
        }
    }
    assert!(opaque_entries >= 4);
}
