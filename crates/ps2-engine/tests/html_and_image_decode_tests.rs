use ps2_engine::html::{BlockKind, HtmlDocument};
use ps2_engine::image_decode::{decode_bmp_to_gs_rgba, decode_image_auto, decode_tga_to_gs_rgba};

#[test]
fn runtime_bmp_and_tga_decoders_produce_gs_rgba_pixels() {
    // 2x2 24-bit bottom-up BMP (row stride = 8 bytes with 2 bytes padding per row)
    let mut bmp = vec![0u8; 54 + 16];
    bmp[0] = b'B';
    bmp[1] = b'M';
    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&2i32.to_le_bytes());
    bmp[22..26].copy_from_slice(&2i32.to_le_bytes());
    bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
    bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
    // Bottom row (y=1): blue, green
    bmp[54..60].copy_from_slice(&[255, 0, 0, 0, 255, 0]);
    // Top row (y=0): red, white
    bmp[62..68].copy_from_slice(&[0, 0, 255, 255, 255, 255]);

    let mut rgba = [0u8; 16];
    let meta = decode_bmp_to_gs_rgba(&bmp, &mut rgba).expect("decode bmp");
    assert_eq!((meta.width, meta.height, meta.byte_len), (2, 2, 16));
    assert_eq!(&rgba[0..4], &[255, 0, 0, 0x80]); // top-left = red, GS alpha 0x80
    assert_eq!(&rgba[8..12], &[0, 0, 255, 0x80]); // bottom-left = blue

    // 2x1 32-bit top-origin RLE TGA
    let mut tga = vec![0u8; 18];
    tga[2] = 10; // RLE truecolor
    tga[12..14].copy_from_slice(&2u16.to_le_bytes());
    tga[14..16].copy_from_slice(&1u16.to_le_bytes());
    tga[16] = 32;
    tga[17] = 0x20; // top-origin
    tga.extend_from_slice(&[0x81, 10, 20, 30, 255]); // repeat 2 pixels BGRA(10,20,30,255)

    let mut rgba2 = [0u8; 8];
    let m2 = decode_tga_to_gs_rgba(&tga, &mut rgba2).expect("decode rle tga");
    assert_eq!((m2.width, m2.height), (2, 1));
    assert_eq!(&rgba2[0..4], &[30, 20, 10, 0x80]);
    assert_eq!(&rgba2[4..8], &[30, 20, 10, 0x80]);

    // Auto-detect dispatches both cleanly
    assert!(decode_image_auto(&bmp, &mut rgba).is_ok());
    assert!(decode_image_auto(&tga, &mut rgba2).is_ok());
}

#[test]
fn html_parser_extracts_title_headings_entities_and_links_while_stripping_scripts() {
    let html = br#"
        <html>
        <head>
            <title>PS2 &amp; Rust</title>
            <style>body { color: red; }</style>
        </head>
        <body>
            <!-- hidden comment -->
            <script>alert("ignore me");</script>
            <h1>Ola PlayStation 2</h1>
            <p>Acao &amp; &lt;HTML&gt; leve.</p>
            <hr>
            <li>Item 1</li>
            <a href="http://info.cern.ch/">Abrir CERN</a>
        </body>
        </html>
    "#;
    let mut doc = HtmlDocument::<64, 16>::new();
    doc.parse_html(html, 48);

    assert_eq!(doc.title_str(), "PS2 & Rust");
    assert_eq!(doc.link_count, 1);
    assert_eq!(doc.links[0].href_str(), "http://info.cern.ch/");
    assert_eq!(doc.links[0].label_str(), "Abrir CERN");

    let kinds: Vec<BlockKind> = doc.lines[..doc.line_count].iter().map(|l| l.kind).collect();
    assert!(kinds.contains(&BlockKind::Heading1));
    assert!(kinds.contains(&BlockKind::Rule));
    assert!(kinds.contains(&BlockKind::ListItem));
    assert!(kinds.contains(&BlockKind::Link));

    let joined: String = doc.lines[..doc.line_count]
        .iter()
        .map(|l| l.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("Ola PlayStation 2"));
    assert!(joined.contains("Acao & <HTML> leve."));
    assert!(!joined.contains("ignore me"));
    assert!(!joined.contains("color: red"));
}

#[test]
fn html_handles_raw_script_lt_and_attr_boundaries_and_uv_saturates_1024() {
    use ps2_engine::ui::encode_uv;

    let html = br#"<script>for (var i = 0; i < 10; i++) { a = "</p>"; }</script>
        <h1>PosScript</h1>
        <a data-href="http://wrong.test" href="http://right.test">Clique</a>"#;
    let mut doc = HtmlDocument::<32, 8>::new();
    doc.parse_html(html, 48);

    let joined: String = doc.lines[..doc.line_count]
        .iter()
        .map(|l| l.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("PosScript"), "text after <script> with '<' must render: {joined}");
    assert!(!joined.contains("for (var i"));
    assert_eq!(doc.link_count, 1);
    assert_eq!(doc.links[0].href_str(), "http://right.test");

    // 1024px UV coordinate must saturate to 0x3FFF (1023.9375) instead of wrapping to 0
    assert_eq!(encode_uv(1024, 1024), 0x3FFF | (0x3FFF << 16));
}

#[test]
fn runtime_png_and_jpeg_decoders_roundtrip_real_encoded_images() {
    use image::{ImageBuffer, ImageFormat, Luma, Rgb, Rgba};
    use std::io::Cursor;

    // 1. Real RGBA PNG (16x12 gradient + varying alpha) -> decode_image_auto
    let rgba_img = ImageBuffer::from_fn(16, 12, |x, y| {
        Rgba([
            (x * 16) as u8,
            (y * 20) as u8,
            ((x + y) * 9) as u8,
            if (x + y) % 2 == 0 { 255 } else { 128 },
        ])
    });
    let mut png_bytes = Vec::new();
    rgba_img
        .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
        .expect("encode RGBA PNG");
    let mut out_png = vec![0u8; 16 * 12 * 4 + 12];
    let meta = decode_image_auto(&png_bytes, &mut out_png).expect("decode RGBA PNG");
    assert_eq!((meta.width, meta.height, meta.byte_len), (16, 12, 16 * 12 * 4));
    for y in 0..12u32 {
        for x in 0..16u32 {
            let p = rgba_img.get_pixel(x, y);
            let dp = ((y * 16 + x) * 4) as usize;
            let expected_a = (((u16::from(p[3])) * 128 + 127) / 255) as u8;
            assert_eq!(
                &out_png[dp..dp + 4],
                &[p[0], p[1], p[2], expected_a],
                "PNG pixel mismatch at ({x}, {y})"
            );
        }
    }

    // 2. Real Grayscale PNG -> decode_image_auto
    let gray_img = ImageBuffer::from_fn(10, 8, |x, y| Luma([(x * 20 + y * 10) as u8]));
    let mut gray_png = Vec::new();
    gray_img
        .write_to(&mut Cursor::new(&mut gray_png), ImageFormat::Png)
        .expect("encode Grayscale PNG");
    let mut out_gray = vec![0u8; 10 * 8 * 4];
    let m_gray = decode_image_auto(&gray_png, &mut out_gray).expect("decode Grayscale PNG");
    assert_eq!((m_gray.width, m_gray.height), (10, 8));
    assert_eq!(&out_gray[0..4], &[0, 0, 0, 0x80]);
    assert_eq!(&out_gray[4..8], &[20, 20, 20, 0x80]);

    // 3. Real Baseline YCbCr JPEG (24x16 solid color blocks) -> decode_image_auto
    let rgb_img = ImageBuffer::from_fn(24, 16, |x, y| {
        if x < 12 && y < 8 {
            Rgb([220u8, 40, 40])
        } else if x >= 12 && y < 8 {
            Rgb([40u8, 200, 60])
        } else {
            Rgb([50u8, 90, 220])
        }
    });
    let mut jpg_bytes = Vec::new();
    rgb_img
        .write_to(&mut Cursor::new(&mut jpg_bytes), ImageFormat::Jpeg)
        .expect("encode Baseline JPEG");
    let mut out_jpg = vec![0u8; 24 * 16 * 4];
    let m_jpg = decode_image_auto(&jpg_bytes, &mut out_jpg).expect("decode Baseline JPEG");
    assert_eq!((m_jpg.width, m_jpg.height, m_jpg.byte_len), (24, 16, 24 * 16 * 4));
    // Verify centers of each color block match within JPEG compression tolerance
    let red_px = &out_jpg[(4 * 24 + 4) * 4..(4 * 24 + 4) * 4 + 4];
    let grn_px = &out_jpg[(4 * 24 + 18) * 4..(4 * 24 + 18) * 4 + 4];
    let blu_px = &out_jpg[(12 * 24 + 12) * 4..(12 * 24 + 12) * 4 + 4];
    assert!(red_px[0] > 180 && red_px[1] < 80 && red_px[2] < 80 && red_px[3] == 0x80, "red={red_px:?}");
    assert!(grn_px[1] > 160 && grn_px[0] < 80 && grn_px[2] < 100 && grn_px[3] == 0x80, "grn={grn_px:?}");
    assert!(blu_px[2] > 180 && blu_px[0] < 90 && blu_px[1] < 130 && blu_px[3] == 0x80, "blu={blu_px:?}");
}

#[test]
fn html_li_anchor_block_reset_title_sanitization_and_jpeg_chroma_guard() {
    use ps2_engine::image_decode::{decode_jpeg_to_gs_rgba, ImageDecodeError};

    let html = b"<head><title>Oi \x07\xFF Caf\xE9 Mundo</title></head>\
        <body>\
        <ul><li><a href=\"/go\">Entrar</a></li></ul>\
        <a href=\"/open\">SemFechar<p>Paragrafo Normal</p>\
        </body>";
    let mut doc = HtmlDocument::<32, 8>::new();
    doc.parse_html(html, 48);

    // Non-ASCII, raw Latin-1, and control bytes in <title> must not swallow following ASCII or corrupt UTF-8
    assert_eq!(doc.title_str(), "Oi Cafe Mundo");

    // <li><a> must not emit an orphaned "-" ListItem line before the Link line
    assert!(
        !doc.lines[..doc.line_count]
            .iter()
            .any(|l| l.kind == BlockKind::ListItem && l.as_str().trim() == "-"),
        "orphan bullet line found: {:?}",
        doc.lines[..doc.line_count]
            .iter()
            .map(|l| (l.kind, l.as_str()))
            .collect::<Vec<_>>()
    );

    // Block tag <p> after unclosed <a> must clear cur_link so paragraph isn't turned into a link
    let p_line = doc.lines[..doc.line_count]
        .iter()
        .find(|l| l.as_str().contains("Paragrafo Normal"))
        .expect("paragraph line present");
    assert_eq!(p_line.kind, BlockKind::Paragraph);
    assert!(p_line.link_idx.is_none());

    // Minimal synthetic JPEG SOF0 claiming 2x2 sampling on Cb (c=1, hv=0x22) must be rejected
    let bad_sof0: [u8; 25] = [
        0xFF, 0xD8, // SOI
        0xFF, 0xC0, 0x00, 17, // SOF0, len=17 (8 + 3*3)
        8, // precision
        0x00, 0x08, // height=8
        0x00, 0x08, // width=8
        3, // 3 components
        1, 0x11, 0, // Y: 1x1
        2, 0x22, 1, // Cb: 2x2 (unsupported chroma > 1x1)
        3, 0x11, 1, // Cr: 1x1
        0xFF, 0xD9, 0x00, 0x00,
    ];
    let mut out = [0u8; 8 * 8 * 4];
    assert_eq!(
        decode_jpeg_to_gs_rgba(&bad_sof0, &mut out),
        Err(ImageDecodeError::UnsupportedFormat)
    );
}

#[test]
fn html_parses_images_decodes_attr_entities_avoids_div_blanks_and_expands_row_span() {
    let pudim_html = br#"<html><head><title>Pudim</title></head><body>
        <div><div class="container">
            <div class="image"><img src="pudim.jpg" alt=""></div>
            <div class="email"><a href="mailto:pudim@pudim.com.br">pudim@pudim.com.br</a></div>
        </div></div>
        <a href="/go?a=1&amp;b=2"><img src="/img.php?x=1&amp;y=2" alt="Foto &amp; Teste"></a>
    </body></html>"#;

    let mut doc = HtmlDocument::<64, 16>::new();
    doc.parse_html(pudim_html, 64);

    assert_eq!(doc.title_str(), "Pudim");
    assert_eq!(doc.image_count, 2);
    assert_eq!(doc.images[0].src_str(), "pudim.jpg");
    assert_eq!(doc.images[0].alt_str(), "");
    assert_eq!(doc.images[0].row_span, 1);
    assert_eq!(doc.images[0].link_idx, None);

    // Second image is inside <a href="/go?a=1&amp;b=2"> with HTML entities in href, src, and alt.
    assert_eq!(doc.images[1].src_str(), "/img.php?x=1&y=2");
    assert_eq!(doc.images[1].alt_str(), "Foto & Teste");
    assert_eq!(doc.images[1].link_idx, Some(1));
    assert_eq!(doc.link_count, 2);
    assert_eq!(doc.links[1].href_str(), "/go?a=1&b=2");

    // Nested <div> wrappers must not emit consecutive blank Paragraph lines or lone "[" / "]" lines.
    for w in doc.lines[..doc.line_count].windows(2) {
        let both_blank = w[0].kind == BlockKind::Paragraph
            && w[0].text_len == 0
            && w[1].kind == BlockKind::Paragraph
            && w[1].text_len == 0;
        assert!(!both_blank, "consecutive blank lines found");
    }
    for line in &doc.lines[..doc.line_count] {
        assert_ne!(line.as_str(), "[");
        assert_ne!(line.as_str(), "]");
    }

    let orig_email_line = doc.links[0].line_idx;
    let orig_img2_line = doc.images[1].line_idx;
    let orig_line_count = doc.line_count;

    // Expanding image 0 from 1 row to 12 rows must shift lines, links, and later images down by +11.
    assert!(doc.set_image_row_span(0, 12));
    assert_eq!(doc.images[0].row_span, 12);
    assert_eq!(doc.line_count, orig_line_count + 11);
    assert_eq!(doc.links[0].line_idx, orig_email_line + 11);
    assert_eq!(doc.images[1].line_idx, orig_img2_line + 11);

    let start = doc.images[0].line_idx as usize;
    for line in &doc.lines[start..start + 12] {
        assert_eq!(line.kind, BlockKind::Image);
        assert_eq!(line.image_idx, Some(0));
    }
    assert_eq!(doc.lines[doc.links[0].line_idx as usize].kind, BlockKind::Link);
}

#[test]
fn rgba_fit_dimensions_and_box_downsampler_preserve_aspect_and_gs_alpha() {
    use ps2_engine::image_decode::{downsample_rgba_into_stride, fit_dimensions};

    assert_eq!(fit_dimensions(640, 480, 256, 256), (256, 192));
    assert_eq!(fit_dimensions(480, 640, 256, 256), (192, 256));
    assert_eq!(fit_dimensions(88, 31, 128, 128), (88, 31));
    assert_eq!(fit_dimensions(1024, 10, 256, 256), (256, 3));
    assert_eq!(fit_dimensions(0, 100, 256, 256), (0, 0));

    // 4x4 image where each 2x2 quadrant has a known RGBA value -> box-downscale to 2x2 inside stride 4
    let mut src = [0u8; 4 * 4 * 4];
    for y in 0..4usize {
        for x in 0..4usize {
            let p = (y * 4 + x) * 4;
            let px = match (x >= 2, y >= 2) {
                (false, false) => [200u8, 40, 20, 0x80],
                (true, false) => [40, 200, 60, 0x40],
                (false, true) => [20, 60, 220, 0x80],
                (true, true) => [100, 100, 100, 0x00],
            };
            src[p..p + 4].copy_from_slice(&px);
        }
    }
    let mut dst = [0xAAu8; 4 * 2 * 4];
    downsample_rgba_into_stride(&src, 4, 4, 2, 2, 4, &mut dst);
    assert_eq!(&dst[0..4], &[200, 40, 20, 0x80]);
    assert_eq!(&dst[4..8], &[40, 200, 60, 0x40]);
    assert_eq!(&dst[16..20], &[20, 60, 220, 0x80]);
    assert_eq!(&dst[20..24], &[100, 100, 100, 0x00]);

    // End-to-end 640x480 JPEG decode + 256x192 aspect-preserving downscale (matches pudim.jpg dimensions)
    use image::{ImageBuffer, ImageFormat, Rgb};
    use std::io::Cursor;
    let big = ImageBuffer::from_fn(640, 480, |x, y| {
        if x < 320 && y < 240 {
            Rgb([210u8, 120, 40])
        } else {
            Rgb([40u8, 130, 210])
        }
    });
    let mut jpg = Vec::new();
    big.write_to(&mut Cursor::new(&mut jpg), ImageFormat::Jpeg)
        .expect("encode 640x480 JPEG");
    let mut decoded = vec![0u8; 640 * 480 * 4];
    let meta = decode_image_auto(&jpg, &mut decoded).expect("decode 640x480 JPEG");
    assert_eq!((meta.width, meta.height), (640, 480));
    let (fw, fh) = fit_dimensions(meta.width, meta.height, 256, 256);
    assert_eq!((fw, fh), (256, 192));
    let mut slot = vec![0u8; 256 * 256 * 4];
    downsample_rgba_into_stride(&decoded, meta.width, meta.height, fw, fh, 256, &mut slot);
    let tl = &slot[(40 * 256 + 40) * 4..(40 * 256 + 40) * 4 + 4];
    let br = &slot[(150 * 256 + 200) * 4..(150 * 256 + 200) * 4 + 4];
    assert!(tl[0] > 180 && tl[2] < 80 && tl[3] == 0x80, "tl={tl:?}");
    assert!(br[2] > 180 && br[0] < 80 && br[3] == 0x80, "br={br:?}");
}
