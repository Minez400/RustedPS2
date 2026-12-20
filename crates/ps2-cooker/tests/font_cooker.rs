use ps2_cooker::font::{
    pack_glyphs_to_ps2font, FontCookOptions, GlyphRasterInput, DEFAULT_CHARSET_PTBR,
};
use ps2_formats::{Ps2FontHeader, Ps2FontView, MAGIC_PS2FONT};

#[test]
fn ps2font_packer_enforces_1px_anti_bleed_gutter_and_unicode_ptbr_lookup() {
    assert!(DEFAULT_CHARSET_PTBR.contains('ç'));
    assert!(DEFAULT_CHARSET_PTBR.contains('ã'));
    assert!(DEFAULT_CHARSET_PTBR.contains('é'));

    let glyphs = vec![
        GlyphRasterInput {
            ch: ' ',
            width: 0,
            height: 0,
            bearing_x: 0,
            bearing_y: 0,
            advance_x: 8,
            alpha: vec![],
        },
        GlyphRasterInput {
            ch: 'A',
            width: 8,
            height: 12,
            bearing_x: 1,
            bearing_y: 0,
            advance_x: 10,
            alpha: vec![255; 8 * 12],
        },
        GlyphRasterInput {
            ch: 'ç',
            width: 8,
            height: 14,
            bearing_x: 0,
            bearing_y: -2,
            advance_x: 9,
            alpha: vec![192; 8 * 14],
        },
    ];

    let cooked = pack_glyphs_to_ps2font(
        &glyphs,
        FontCookOptions {
            pixel_height: 16,
            line_height: 20,
            ascent: 14,
            use_psmt4: true,
        },
    )
    .expect("pack ps2font");

    assert_eq!(cooked.header.magic, MAGIC_PS2FONT);
    assert_eq!(Ps2FontHeader::SIZE, 16);

    let view = Ps2FontView::parse(&cooked.bytes).expect("parse zero-copy ps2font view");
    assert_eq!(view.header.glyph_count, 3);
    assert_eq!(view.tex_bytes().as_ptr() as usize % 16, 0);

    let g_a = view.find_glyph('A').expect("'A' exists");
    let g_c = view.find_glyph('ç').expect("'ç' exists");
    assert!(g_a.u0 >= 1 && g_a.v0 >= 1, "expected >= 1px border gutter");
    // Os retangulos de glifos no atlas nao podem colidir (respeitando gutter >= 1px)
    assert!(
        g_c.u0 > g_a.u1 || g_c.v0 > g_a.v1,
        "expected >= 1px separation between glyphs"
    );
    assert!(view.find_glyph('Ω').is_none());
}
