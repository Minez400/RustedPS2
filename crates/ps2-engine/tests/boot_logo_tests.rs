use ps2_engine::app::{AppConfig, Ps2App};
use ps2_engine::boot_ini::{parse_boot_ini, probe_boot_ini, BootIniConfig};
use ps2_engine::boot_logo::{
    decode_boot_logo_rplg, resolve_should_show_boot_logo, BOOT_LOGO_RPLG,
};
use ps2_formats::fnv1a_64;

#[test]
fn boot_ini_parses_sections_booleans_duration_and_comments() {
    let raw = "\u{FEFF}; header comment\n[video]\nshow_logo=false\n[boot]\n# skip logo\nshow_logo = false ; inline\nlogo_duration = 2.4\n";
    let cfg = parse_boot_ini(raw);
    assert!(cfg.has_show_logo_override);
    assert!(!cfg.show_logo);
    assert!((cfg.logo_duration_secs - 2.4).abs() < 1e-4);

    let yes_cfg = parse_boot_ini("logo=ON\nduration=0.5\n");
    assert!(yes_cfg.has_show_logo_override);
    assert!(yes_cfg.show_logo);
    assert!((yes_cfg.logo_duration_secs - 0.5).abs() < 1e-4);

    let unrelated = parse_boot_ini("[other]\nshow_logo=false\n");
    assert!(!unrelated.has_show_logo_override);
    assert!(unrelated.show_logo);

    // .ini overrides #[ps2::main] default, while missing .ini falls back cleanly
    assert!(!resolve_should_show_boot_logo(cfg, Some(true)));
    assert!(!resolve_should_show_boot_logo(BootIniConfig::default(), Some(false)));
    assert!(resolve_should_show_boot_logo(BootIniConfig::default(), None));

    // Also test workspace rustedps2.ini stays parseable
    let workspace_ini = include_str!("../../../rustedps2.ini");
    let ws = parse_boot_ini(workspace_ini);
    assert!(ws.has_show_logo_override && ws.show_logo);
    assert!((ws.logo_duration_secs - 2.4).abs() < 1e-4);
    assert!((BootIniConfig::default().logo_duration_secs - 2.4).abs() < 1e-4);
    let _ = (fnv1a_64("rustedps2.ini"), probe_boot_ini(None));
}

#[test]
fn vram_align_to_page_rounds_cursor_to_32_block_boundary() {
    let mut vram = ps2_gs::vram::VramAllocator::new();
    let _ = vram.alloc_clut(256, ps2_formats::PixelStorageMode::Psmct32);
    let before = vram.cursor_blocks();
    assert_ne!(before % 32, 0);
    let page = vram.align_to_page().expect("page align");
    let after = vram.cursor_blocks();
    assert_eq!(after % 32, 0);
    assert_eq!(after, page * 32);
    assert!(after > before);
}

#[test]
fn embedded_rustedps2_boot_logo_rplg_decodes_cleanly_and_restores_vram() {
    let mut clut = [0u8; 64];
    let mut packed = vec![0u8; (256 * 256) / 2];
    let hdr = decode_boot_logo_rplg(BOOT_LOGO_RPLG, &mut clut, &mut packed)
        .expect("decode embedded RPLG boot logo");
    assert_eq!((hdr.width, hdr.height, hdr.bpp), (256, 256, 4));
    assert_eq!(hdr.psm(), ps2_formats::PixelStorageMode::Psmt4);
    assert_eq!((hdr.bg_r, hdr.bg_g, hdr.bg_b), (0, 0, 0));
    assert!(BOOT_LOGO_RPLG.len() < 12_000, "boot logo should stay lightweight (<12 KB)");
    assert_eq!(&clut[0..4], &[0, 0, 0, 0x80]);
    assert_eq!(&clut[60..64], &[255, 255, 255, 0x80]);

    // Must contain both black backdrop (idx 0) and non-zero B&W artwork pixels across 4-bit nibbles
    let mut bg_px = 0usize;
    let mut fg_px = 0usize;
    for &byte in &packed {
        for nib in [byte & 0x0F, byte >> 4] {
            if nib == 0 {
                bg_px += 1;
            } else {
                fg_px += 1;
            }
        }
    }
    assert!(bg_px > 20_000 && fg_px > 10_000);

    // Running splash in host mode must restore exact VRAM cursor & clear color afterwards
    let mut app = Ps2App::init(AppConfig::default());
    let vram_before = app.memory_stats().vram_free_bytes;
    let clear_before = app.world.clear_color;

    app.run_boot_logo_splash(Some(false));
    assert_eq!(app.memory_stats().vram_free_bytes, vram_before);

    app.run_boot_logo_splash(Some(true));
    assert_eq!(app.memory_stats().vram_free_bytes, vram_before);
    assert_eq!(app.world.clear_color, clear_before);
}
