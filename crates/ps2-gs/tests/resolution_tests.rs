use ps2_formats::PixelStorageMode;
use ps2_gs::render::GsDoubleBuffer;
use ps2_gs::vram::{VramAllocator, VramError, GS_VRAM_BYTES};
use ps2_hal::gs_priv::{FramebufferDepth, Resolution, PMODE_RC1_RC2_FILTERED};
use ps2_hal::syscall::VideoMode;

#[test]
fn resolution_presets_match_ps2sdk_crtc_timings() {
    let r320 = Resolution::Ntsc320x224;
    assert_eq!(r320.dimensions(), (320, 224));
    let t320 = r320.crtc_timing(false);
    assert_eq!(t320.video_mode, VideoMode::Ntsc);
    assert!(!t320.interlaced);
    assert!(t320.frame_mode);
    assert_eq!(t320.magh, 7);
    assert_eq!(t320.dw, 2559);
    assert_eq!(t320.dh1, 223);
    assert_eq!(t320.dy, 26);

    let r512 = Resolution::Ntsc512x448;
    assert_eq!(r512.dimensions(), (512, 448));
    assert_eq!(r512.crtc_timing(true).magh, 4);

    let r480p = Resolution::Ntsc640x448Progressive;
    assert_eq!(r480p.crtc_timing(false).video_mode, VideoMode::Dtv480p);
    assert_eq!(r480p.crtc_timing(false).dx, 312);

    let rpal = Resolution::Pal640x512;
    assert_eq!(rpal.dimensions(), (640, 512));
    assert!((rpal.target_hz() - 50.0).abs() < 0.01);
    let tpal = rpal.crtc_timing(true);
    assert_eq!(tpal.video_mode, VideoMode::Pal);
    assert_eq!(tpal.dx, 680);
    assert_eq!(tpal.dy, 72);
    assert_eq!(tpal.dh1, 511);
    assert_eq!(tpal.dh2, 510);
}

#[test]
fn vram_reconfigure_display_handles_bit16_and_texture_invalidation_safely() {
    let mut vram = VramAllocator::new();
    let d_hi = vram
        .reconfigure_display(640, 448, FramebufferDepth::Bit32)
        .expect("640x448 Bit32 fits in 4MB");
    assert_eq!(d_hi.fb0.psm, PixelStorageMode::Psmct32);
    assert_eq!(d_hi.zb.psm, PixelStorageMode::Psmz24);
    assert!(!d_hi.textures_invalidated);
    let free_32 = vram.usage().free_bytes;
    assert!(free_32 < 800 * 1024);

    // Mudar para 16-bit na mesma resolucao libera ~1.68 MB de VRAM extra
    let d_16 = vram
        .reconfigure_display(640, 448, FramebufferDepth::Bit16)
        .expect("640x448 Bit16 fits");
    assert_eq!(d_16.fb0.psm, PixelStorageMode::Psmct16s);
    assert_eq!(d_16.zb.psm, PixelStorageMode::Psmz16s);
    assert!(vram.usage().free_bytes > free_32 + 1_500_000);

    // Encolhe para 320x224 16-bit e aloca textura
    let d_lo = vram
        .reconfigure_display(320, 224, FramebufferDepth::Bit16)
        .expect("320x224 Bit16 fits");
    assert!(vram.usage().free_bytes > (GS_VRAM_BYTES as u32) - 600 * 1024);
    assert!(!d_lo.textures_invalidated);

    let tex = vram
        .alloc_texture(128, 128, PixelStorageMode::Psmt8)
        .expect("texture allocates");
    assert!(tex.tbp >= vram.usage().pinned_blocks);

    // Crescer de 320x224 -> 640x448 invade regiao onde a textura estava -> invalida limpo!
    let d_grow = vram
        .reconfigure_display(640, 448, FramebufferDepth::Bit32)
        .expect("grow back to 640x448 succeeds");
    assert!(d_grow.textures_invalidated);
    assert_eq!(vram.usage().used_blocks, vram.usage().pinned_blocks);
}

#[test]
fn vram_reconfigure_rejects_zero_or_impossible_dimensions_without_corrupting_state() {
    let mut vram = VramAllocator::new();
    let _ = vram.reconfigure_display(320, 224, FramebufferDepth::Bit16).unwrap();
    let before = vram.usage();

    let err = vram.reconfigure_display(4096, 4096, FramebufferDepth::Bit32);
    assert_eq!(err, Err(VramError::OutOfMemory));
    assert_eq!(vram.usage(), before);

    let err_zero = vram.reconfigure_display(0, 448, FramebufferDepth::Bit16);
    assert_eq!(err_zero, Err(VramError::InvalidDimensions));
    assert_eq!(vram.usage(), before);
}

#[test]
fn double_buffer_reconfigure_updates_frame_and_depth_metadata() {
    let mut vram = VramAllocator::new();
    let mut db = GsDoubleBuffer::new(0, 140, 10, PixelStorageMode::Psmct32);
    let layout = db
        .reconfigure_layout(&mut vram, Resolution::Ntsc320x224, FramebufferDepth::Bit16, false)
        .expect("reconfigure_layout succeeds");
    assert_eq!(db.fbw(), layout.fb0.fbw);
    assert_eq!(db.psm(), PixelStorageMode::Psmct16s);
    assert_eq!(db.draw_fbp(), layout.fb0.fbp);
    assert_eq!(db.display_fbp(), layout.fb1.fbp);
}

#[test]
fn pmode_filtered_uses_symmetric_50_50_blend_alpha() {
    let alp = (PMODE_RC1_RC2_FILTERED >> 8) & 0xFF;
    assert_eq!(alp, 0x40, "RC1+RC2 flicker filter must blend 50/50 (0x40), not asymmetric");
}

#[test]
fn all_ps2_resolution_presets_fit_4mb_vram_and_encode_valid_crtc() {
    let presets = Resolution::all_presets();
    assert_eq!(presets.len(), 22);

    for &res in presets {
        let (w, h) = res.dimensions();
        assert!(w >= 256 && h >= 224);

        let min_depth = res.min_depth();
        let mut vram = VramAllocator::new();
        let layout = vram
            .reconfigure_display(w, h, min_depth)
            .unwrap_or_else(|e| panic!("preset {:?} ({w}x{h} {min_depth:?}) failed VRAM: {e:?}", res));
        assert_eq!(layout.fb0.psm, min_depth.fb_psm());

        let t = res.crtc_timing(res.is_interlaced());
        assert_eq!(t.interlaced, res.is_interlaced());
        assert_eq!(t.frame_mode, !res.is_interlaced());
        assert!(t.dw >= 1279);
    }

    let t720 = Resolution::Dtv720p.crtc_timing(false);
    assert_eq!(t720.video_mode, VideoMode::Dtv720p);
    assert_eq!(Resolution::Dtv720p.dimensions(), (640, 360));
    assert_eq!((t720.magh, t720.magv, t720.dx, t720.dy), (1, 1, 302, 24));
    assert_eq!(
        Resolution::Dtv1080i.crtc_timing(true).video_mode,
        VideoMode::Dtv1080i
    );
    assert_eq!(
        Resolution::Dtv576p.crtc_timing(false).video_mode,
        VideoMode::Dtv576p
    );
    assert_eq!(
        Resolution::Vga800x600.crtc_timing(false).video_mode,
        VideoMode::Vga800_60
    );
    assert_eq!(
        Resolution::Vga640x768.crtc_timing(false).video_mode,
        VideoMode::Vga1024_60
    );
    assert!(Resolution::Dtv720p.supports_depth(FramebufferDepth::Bit32));
    assert!(!Resolution::Dtv1080i.supports_depth(FramebufferDepth::Bit32));
    assert!(Resolution::Vga640x480.supports_depth(FramebufferDepth::Bit32));
}
