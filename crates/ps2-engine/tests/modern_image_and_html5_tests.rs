use ps2_engine::css_lite::{parse_hex_or_rgb_color, parse_inline_style, TextAlign};
use ps2_engine::html::{BlockKind, HtmlDocument};
use ps2_engine::html_forms::{FormMethod, InputKind};
use ps2_engine::image_decode::{
    decode_gif_to_gs_rgba, decode_ico_to_gs_rgba, decode_image_auto, decode_jpeg_with_max_dim,
    decode_png_to_gs_rgba, looks_like_image_bytes, pack_rgba_to_psmct16_dithered,
};
use ps2_engine::texture::TextureCache;
use ps2_formats::PixelStorageMode;
use ps2_gs::vram::VramAllocator;

/// Builds a minimal real ITU-T T.81 Progressive (`SOF2`) 8x8 grayscale JPEG with 3 scans:
/// 1) DC first (`Ss=0, Se=0, Ah=0, Al=1`)
/// 2) DC refine (`Ss=0, Se=0, Ah=1, Al=0`)
/// 3) AC first (`Ss=1, Se=63, Ah=0, Al=0`, EOB)
fn build_minimal_sof2_gray_8x8(dc_val: i16) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0xFF, 0xD8]); // SOI
    // DQT id=0, 8-bit, all 1s
    out.extend_from_slice(&[0xFF, 0xDB, 0x00, 67, 0x00]);
    out.extend_from_slice(&[1u8; 64]);
    // SOF2: 8-bit, 8x8, 1 comp (id=1, 1x1, q=0)
    out.extend_from_slice(&[0xFF, 0xC2, 0x00, 11, 8, 0, 8, 0, 8, 1, 1, 0x11, 0]);
    // DHT DC id=0: 1-bit code `0` -> sym 0 (cat 0), 2-bit code `10` -> sym 7 (cat 7)
    out.extend_from_slice(&[0xFF, 0xC4, 0x00, 21, 0x00]);
    let mut counts_dc = [0u8; 16];
    counts_dc[0] = 1; // 1-bit: 0 -> sym 0
    counts_dc[1] = 1; // 2-bit: 10 -> sym 7
    out.extend_from_slice(&counts_dc);
    out.extend_from_slice(&[0x00, 0x07]);
    // DHT AC id=0: 1-bit code `0` -> sym 0x00 (EOB)
    out.extend_from_slice(&[0xFF, 0xC4, 0x00, 20, 0x10]);
    let mut counts_ac = [0u8; 16];
    counts_ac[0] = 1;
    out.extend_from_slice(&counts_ac);
    out.push(0x00);

    // Scan 1: DC first (Ss=0, Se=0, Ah=0, Al=1). Shift dc_val >> 1 into 7-bit positive value.
    let shifted = (dc_val >> 1) as u8; // assume 64..127 -> 7-bit magnitude
    let lsb = (dc_val & 1) as u8;
    out.extend_from_slice(&[0xFF, 0xDA, 0x00, 8, 1, 1, 0x00, 0, 0, 0x01]);
    // Bits: `10` (sym 7) + 7 bits of `shifted` = 9 bits -> pad with 1s to 16 bits
    let b0 = 0b1000_0000 | (shifted >> 1);
    let b1 = ((shifted & 1) << 7) | 0x7F;
    out.push(b0);
    if b0 == 0xFF {
        out.push(0x00);
    }
    out.push(b1);
    if b1 == 0xFF {
        out.push(0x00);
    }

    // Scan 2: DC refine (Ss=0, Se=0, Ah=1, Al=0): 1 bit `lsb` (pad with 0s to avoid unstuffed 0xFF)
    out.extend_from_slice(&[0xFF, 0xDA, 0x00, 8, 1, 1, 0x00, 0, 0, 0x10]);
    out.push(lsb << 7);

    // Scan 3: AC first (Ss=1, Se=63, Ah=0, Al=0): 1-bit `0` -> EOB
    out.extend_from_slice(&[0xFF, 0xDA, 0x00, 8, 1, 1, 0x00, 1, 63, 0x00]);
    out.push(0x00);

    out.extend_from_slice(&[0xFF, 0xD9]); // EOI
    out
}

#[test]
fn jpeg_progressive_sof2_and_scaled_idct_1600x1200_decode_cleanly() {
    use image::{ImageBuffer, ImageFormat, Rgb};
    use std::io::Cursor;

    // 1. Progressive SOF2 with DC refinement: dc_val = 201 -> pixel ~= 128 + 201/8 = 153
    let sof2 = build_minimal_sof2_gray_8x8(201);
    let mut scratch = vec![0i16; 4096];
    let mut rgba = vec![0u8; 8 * 8 * 4];
    let meta = decode_jpeg_with_max_dim(&sof2, 512, &mut scratch, &mut rgba).expect("SOF2 decode");
    assert_eq!((meta.width, meta.height), (8, 8));
    assert!((i32::from(rgba[0]) - 153).abs() <= 2, "got px={:?}", &rgba[0..4]);
    assert_eq!(rgba[3], 0x80);

    // 2. Oversized 1600x1200 Baseline JPEG decoded with max_dim=512 -> 400x300 (scale_shift=2, 1/4 IDCT)
    let big = ImageBuffer::from_fn(1600, 1200, |x, y| {
        if x < 800 && y < 600 {
            Rgb([220u8, 40, 40])
        } else {
            Rgb([30u8, 80, 220])
        }
    });
    let mut jpg = Vec::new();
    big.write_to(&mut Cursor::new(&mut jpg), ImageFormat::Jpeg)
        .expect("encode 1600x1200 jpeg");
    let mut out_400 = vec![0u8; 400 * 300 * 4];
    let m2 = decode_jpeg_with_max_dim(&jpg, 512, &mut scratch, &mut out_400)
        .expect("scaled IDCT decode");
    assert_eq!((m2.width, m2.height), (400, 300));
    let tl = &out_400[(50 * 400 + 50) * 4..(50 * 400 + 50) * 4 + 4];
    let br = &out_400[(220 * 400 + 300) * 4..(220 * 400 + 300) * 4 + 4];
    assert!(tl[0] > 180 && tl[2] < 80 && tl[3] == 0x80, "tl={tl:?}");
    assert!(br[2] > 180 && br[0] < 80 && br[3] == 0x80, "br={br:?}");
}

#[test]
fn png_sub8bit_adam7_gif89a_and_ico_decoders_work_zero_alloc() {
    use image::{ImageBuffer, ImageFormat, Rgba};
    use std::io::Cursor;

    // 1. GIF89a (4x2) with transparent pixel at index 0 and solid red at index 1
    let mut gif = Vec::new();
    gif.extend_from_slice(b"GIF89a");
    gif.extend_from_slice(&4u16.to_le_bytes());
    gif.extend_from_slice(&2u16.to_le_bytes());
    gif.extend_from_slice(&[0x80, 0, 0]); // GCT 2 entries (2^(0+1))
    gif.extend_from_slice(&[0, 0, 0, 240, 20, 30]); // idx 0 black, idx 1 red
    // GCE: transparent index = 0
    gif.extend_from_slice(&[0x21, 0xF9, 4, 0x01, 0, 0, 0, 0]);
    // Image descriptor 4x2 at (0,0)
    gif.extend_from_slice(&[0x2C, 0, 0, 0, 0, 4, 0, 2, 0, 0]);
    // LZW min_code_size=2 (clear=4, end=5), 3-bit codes:
    // clear(4), 1, 0, 1, 0, 0, 1, 0, 1, end(5) -> pack LSB-first
    gif.push(2);
    let codes: [u16; 10] = [4, 1, 0, 1, 0, 0, 1, 0, 1, 5];
    let mut bits = 0u64;
    let mut bit_len = 0u32;
    for c in codes {
        bits |= u64::from(c) << bit_len;
        bit_len += 3;
    }
    let nbytes = bit_len.div_ceil(8) as usize;
    gif.push(nbytes as u8);
    for i in 0..nbytes {
        gif.push(((bits >> (i * 8)) & 0xFF) as u8);
    }
    gif.extend_from_slice(&[0x00, 0x3B]); // block terminator + trailer

    assert!(looks_like_image_bytes(&gif));
    let mut out_gif = [0u8; 4 * 2 * 4];
    let mg = decode_gif_to_gs_rgba(&gif, &mut out_gif).expect("decode gif89a");
    assert_eq!((mg.width, mg.height), (4, 2));
    assert_eq!(&out_gif[0..4], &[240, 20, 30, 0x80]); // pixel 0 = red opaque
    assert_eq!(&out_gif[4..8], &[0, 0, 0, 0x00]); // pixel 1 = transparent

    // 2. PNG-embedded ICO (8x8)
    let icon_img = ImageBuffer::from_fn(8, 8, |x, y| {
        if (x + y) % 2 == 0 {
            Rgba([10u8, 120, 250, 255])
        } else {
            Rgba([0u8, 0, 0, 0])
        }
    });
    let mut png_entry = Vec::new();
    icon_img
        .write_to(&mut Cursor::new(&mut png_entry), ImageFormat::Png)
        .expect("encode png for ico");
    let mut ico = vec![0u8; 6 + 16];
    ico[2] = 1; // type=ICO
    ico[4] = 1; // count=1
    ico[6] = 8; // width
    ico[7] = 8; // height
    ico[12..14].copy_from_slice(&32u16.to_le_bytes());
    ico[14..18].copy_from_slice(&(png_entry.len() as u32).to_le_bytes());
    ico[18..22].copy_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(&png_entry);

    assert!(looks_like_image_bytes(&ico));
    let mut out_ico = vec![0u8; 8 * 8 * 4 + 32];
    let mi = decode_ico_to_gs_rgba(&ico, &mut out_ico).expect("decode ico");
    assert_eq!((mi.width, mi.height), (8, 8));
    assert_eq!(&out_ico[0..4], &[10, 120, 250, 0x80]);
    assert_eq!(&out_ico[4..8], &[0, 0, 0, 0x00]);
    assert!(decode_image_auto(&ico, &mut out_ico).is_ok());

    // 3. Synthetic 4-bit indexed Adam7 PNG (2x2) using stored zlib block
    // Pass 0 (0,0,8,8): 1x1 -> filter 0 + nibble (idx=1 << 4) = [0, 0x10]
    // Pass 5 (1,0,2,2): 1x1 -> filter 0 + nibble (idx=2 << 4) = [0, 0x20]
    // Pass 6 (0,1,1,2): 2x1 -> filter 0 + nibbles (idx=3, idx=0) = [0, 0x30]
    let raw_adam7: [u8; 6] = [0, 0x10, 0, 0x20, 0, 0x30];
    let mut zlib = vec![0x78, 0x01, 0x01]; // zlib header + final stored block
    let rlen = raw_adam7.len() as u16;
    zlib.extend_from_slice(&rlen.to_le_bytes());
    zlib.extend_from_slice(&(!rlen).to_le_bytes());
    zlib.extend_from_slice(&raw_adam7);
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in &raw_adam7 {
        s1 = (s1 + u32::from(b)) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    zlib.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());

    let mut png = Vec::new();
    png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let push_chunk = |dst: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]| {
        dst.extend_from_slice(&(body.len() as u32).to_be_bytes());
        dst.extend_from_slice(tag);
        dst.extend_from_slice(body);
        dst.extend_from_slice(&[0, 0, 0, 0]);
    };
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&2u32.to_be_bytes());
    ihdr[4..8].copy_from_slice(&2u32.to_be_bytes());
    ihdr[8] = 4; // 4-bit depth
    ihdr[9] = 3; // indexed palette
    ihdr[12] = 1; // Adam7 interlaced
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(
        &mut png,
        b"PLTE",
        &[0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255],
    );
    push_chunk(&mut png, b"IDAT", &zlib);
    push_chunk(&mut png, b"IEND", &[]);

    let mut out_a7 = [0u8; 2 * 2 * 4 + 16];
    let ma = decode_png_to_gs_rgba(&png, &mut out_a7).expect("decode 4-bit Adam7 PNG");
    assert_eq!((ma.width, ma.height), (2, 2));
    assert_eq!(&out_a7[0..4], &[255, 0, 0, 0x80]); // (0,0) = idx 1 red
    assert_eq!(&out_a7[4..8], &[0, 255, 0, 0x80]); // (1,0) = idx 2 green
    assert_eq!(&out_a7[8..12], &[0, 0, 255, 0x80]); // (0,1) = idx 3 blue
    assert_eq!(&out_a7[12..16], &[0, 0, 0, 0x80]); // (1,1) = idx 0 black
}

#[test]
fn psmct16_bayer_packing_and_vram_half_footprint() {
    // Verify exact GS PSMCT16 RGBA5551 bit layout on primary + transparent colors
    let rgba: [u8; 16] = [
        255, 0, 0, 0x80, // red -> 0x801F
        0, 255, 0, 0x80, // green -> 0x83E0
        0, 0, 255, 0x80, // blue -> 0xFC00
        255, 255, 255, 0x00, // transparent -> A=0 -> 0x7FFF
    ];
    let mut out = [0u8; 8];
    pack_rgba_to_psmct16_dithered(&rgba, 4, 1, 4, &mut out);
    assert_eq!(u16::from_le_bytes([out[0], out[1]]), 0x801F);
    assert_eq!(u16::from_le_bytes([out[2], out[3]]), 0x83E0);
    assert_eq!(u16::from_le_bytes([out[4], out[5]]), 0xFC00);
    assert_eq!(u16::from_le_bytes([out[6], out[7]]), 0x7FFF);

    // 256x256 PSMCT16 must occupy exactly 16 pages = 512 GS blocks (half of PSMCT32's 1024 blocks)
    let mut vram = VramAllocator::new();
    let mut cache = TextureCache::<16>::new();
    let h16 = cache
        .alloc_dynamic_rgb5551("slot16", 256, 256, true, &mut vram)
        .expect("alloc PSMCT16");
    let info = cache.get(h16).expect("texture info");
    assert_eq!(info.psm, PixelStorageMode::Psmct16);
    assert_eq!(info.blocks, 512);
    assert!(cache.update_dynamic_rgb5551(h16, &vec![0u8; 256 * 256 * 2]).is_ok());
}

#[test]
fn html5_ptbr_utf8_entities_css_lite_forms_and_reader_mode() {
    // 1. CSS-Lite color & display:none parsing
    let st = parse_inline_style(b"color: #1a73e8; background-color: rgb(30, 60, 90); text-align: center;");
    assert!(!st.hidden);
    assert_eq!(st.fg, Some([0x1a, 0x73, 0xe8]));
    assert_eq!(st.bg, Some([30, 60, 90]));
    assert_eq!(st.align, TextAlign::Center);
    assert_eq!(parse_hex_or_rgb_color(b"#f00"), Some([255, 0, 0]));
    assert!(parse_inline_style(b"display: none !important").hidden);

    // 2. HTML5 semantics, PT-BR UTF-8, numeric entities, tracker filtering, base & meta refresh
    let html = "<html><head>\
        <title>Ação &amp; Café</title>\
        <base href=\"https://pt.wikipedia.org/wiki/\">\
        <meta http-equiv=\"refresh\" content=\"0;url=/novo\">\
        </head><body>\
        <div style=\"display: none\">Cookie Banner Oculto</div>\
        <span hidden>Segredo</span>\
        <h1 style=\"text-align: center; color: #f00\">A&#231;&#227;o &#x2014; Caf&eacute;</h1>\
        <blockquote>Citacao importante</blockquote>\
        <ol><li>Primeiro</li><li>Segundo</li></ol>\
        <table><tr><th>ColA</th><th>ColB</th></tr><tr><td>10</td><td>20</td></tr></table>\
        <noscript><p>Visivel sem JS</p></noscript>\
        <img src=\"track.gif\" width=\"1\" height=\"1\">\
        <img src=\"data:image/gif;base64,R0lG\" data-src=\"/foto.jpg\" alt=\"Foto Real\">\
        </body></html>";
    let mut doc = HtmlDocument::<128, 32>::new();
    doc.parse_html(html.as_bytes(), 64);

    assert_eq!(doc.title_str(), "Ação & Café");
    assert_eq!(doc.base_href_str(), "https://pt.wikipedia.org/wiki/");
    assert_eq!(doc.meta_refresh_str(), "/novo");
    // 1x1 tracker discarded, lazy data-src promoted!
    assert_eq!(doc.image_count, 1);
    assert_eq!(doc.images[0].src_str(), "/foto.jpg");

    let joined: String = doc.lines[..doc.line_count]
        .iter()
        .map(|l| l.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!joined.contains("Cookie Banner"), "display:none leaked: {joined}");
    assert!(!joined.contains("Segredo"), "hidden leaked: {joined}");
    assert!(joined.contains("Ação - Café"), "UTF-8/numeric entities failed: {joined}");
    assert!(joined.contains("1. Primeiro") && joined.contains("2. Segundo"));
    assert!(joined.contains("ColA | ColB") && joined.contains("10 | 20"));
    assert!(joined.contains("Visivel sem JS"));
    let h1 = doc.lines[..doc.line_count]
        .iter()
        .find(|l| l.kind == BlockKind::Heading1)
        .expect("h1");
    assert_eq!(h1.align, TextAlign::Center);
    assert_eq!(h1.fg, Some([255, 0, 0]));
    assert!(doc.lines[..doc.line_count].iter().any(|l| l.kind == BlockKind::Quote));
    assert!(doc.lines[..doc.line_count].iter().any(|l| l.kind == BlockKind::TableRow));

    // 3. HTML Forms (POST + GET)
    let form_html = br#"<form action="/html/" method="post">
        <input type="text" name="q" value="playstation 2" placeholder="Buscar">
        <input type="hidden" name="kl" value="br-pt">
        <input type="submit" value="Buscar">
    </form>"#;
    let mut fdoc = HtmlDocument::<64, 16>::new();
    fdoc.parse_html(form_html, 64);
    assert_eq!(fdoc.form_count, 1);
    assert_eq!(fdoc.input_count, 3);
    assert_eq!(fdoc.inputs[0].kind, InputKind::Text);
    assert_eq!(fdoc.inputs[1].kind, InputKind::Hidden);
    assert_eq!(fdoc.inputs[2].kind, InputKind::Submit);

    let mut out_url = [0u8; 256];
    let mut out_body = [0u8; 256];
    let (method, ulen, blen) = fdoc
        .build_form_submission(0, "https://html.duckduckgo.com/", &mut out_url, &mut out_body)
        .expect("build post");
    assert_eq!(method, FormMethod::Post);
    assert_eq!(core::str::from_utf8(&out_url[..ulen]).unwrap(), "https://html.duckduckgo.com/html/");
    assert_eq!(core::str::from_utf8(&out_body[..blen]).unwrap(), "q=playstation+2&kl=br-pt");

    // 4. Reader Mode extracts <article> and drops <header><nav> and <footer>
    let news_html = br#"<html><head><title>Portal Noticias</title></head><body>
        <header><nav><a href="/a">Menu1</a><a href="/b">Menu2</a></nav></header>
        <main><article>
            <h1>Noticia Principal</h1>
            <p>Este e o texto principal da materia com conteudo suficiente para o modo leitura ativar.</p>
            <img src="foto.jpg" alt="Capa">
        </article></main>
        <footer>Rodape do Portal</footer>
    </body></html>"#;
    let mut rdoc = HtmlDocument::<64, 16>::new();
    rdoc.parse_html_with_options(news_html, 64, true);
    assert_eq!(rdoc.title_str(), "Portal Noticias");
    let rjoined: String = rdoc.lines[..rdoc.line_count]
        .iter()
        .map(|l| l.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rjoined.contains("Noticia Principal"));
    assert!(rjoined.contains("texto principal"));
    assert!(!rjoined.contains("Menu1"), "nav leaked in reader mode: {rjoined}");
    assert!(!rjoined.contains("Rodape"), "footer leaked in reader mode: {rjoined}");
    assert_eq!(rdoc.image_count, 1);

    // 5. `<li><div><a>` must not emit orphan `-` lines
    let mut ldoc = HtmlDocument::<32, 8>::new();
    ldoc.parse_html(b"<ul><li><div><a href=\"/n1\">Noticia 1</a></div></li></ul>", 64);
    assert!(!ldoc.lines[..ldoc.line_count].iter().any(|l| l.as_str().trim() == "-"));
}
