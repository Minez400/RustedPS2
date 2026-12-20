use ps2_hal::video_mode::{FramebufferDepth, Resolution, ALL_RESOLUTIONS};

#[test]
fn all_22_video_presets_have_valid_dimensions_depths_and_crtc_invariants() {
    assert_eq!(Resolution::all_presets().len(), 22);
    assert_eq!(ALL_RESOLUTIONS.len(), 22);

    for &res in &ALL_RESOLUTIONS {
        let (w, h) = res.dimensions();
        assert!((256..=960).contains(&w), "invalid width for {res:?}: {w}");
        assert!((224..=768).contains(&h), "invalid height for {res:?}: {h}");
        assert_eq!(res.width(), w);
        assert_eq!(res.height(), h);
        assert!(!res.label().is_empty(), "empty label for {res:?}");
        assert!(
            res.target_hz() >= 50.0 && res.target_hz() <= 75.0,
            "unexpected Hz for {res:?}: {}",
            res.target_hz()
        );

        // Depth compatibility contract
        assert!(res.supports_depth(FramebufferDepth::Bit16));
        let rec32 = res.recommended_depth(FramebufferDepth::Bit32);
        assert!(res.supports_depth(rec32));
        if res.min_depth() == FramebufferDepth::Bit16 {
            assert!(!res.supports_depth(FramebufferDepth::Bit32));
            assert_eq!(rec32, FramebufferDepth::Bit16);
        }

        // CRTC timing invariants (without and with flicker filter)
        let t_off = res.crtc_timing(false);
        let t_on = res.crtc_timing(true);
        assert_eq!(t_off.interlaced, res.is_interlaced());
        assert_eq!(t_on.interlaced, res.is_interlaced());
        assert!(t_off.dw > 0 && t_off.dh1 > 0 && t_off.dh2 > 0);
        assert!(!t_off.flicker_filter);

        if res.is_interlaced() {
            assert!(!t_off.frame_mode);
            assert!(t_on.flicker_filter);
            assert!(
                t_on.dh2 < t_on.dh1,
                "interlaced flicker filter must trim dh2 below dh1 for {res:?}"
            );
        } else {
            assert!(t_off.frame_mode);
            assert!(!t_on.flicker_filter);
            assert_eq!(t_on.dh1, t_on.dh2);
        }
    }
}

#[test]
fn hdtv_and_widescreen_presets_match_expected_ps2_hardware_timings() {
    assert_eq!(Resolution::Dtv720p.dimensions(), (640, 360));
    assert!(Resolution::Dtv720p.is_widescreen());
    assert!(!Resolution::Dtv720p.is_interlaced());
    let t720 = Resolution::Dtv720p.crtc_timing(false);
    assert_eq!((t720.magh, t720.magv), (1, 1));
    assert_eq!((t720.dw, t720.dh2), (1279, 719));

    assert_eq!(Resolution::Dtv1080i.dimensions(), (960, 540));
    assert_eq!(Resolution::Dtv1080i.min_depth(), FramebufferDepth::Bit16);
    assert!(Resolution::Dtv1080i.is_widescreen());
    assert!(Resolution::Dtv1080i.is_interlaced());

    assert_eq!(Resolution::Dtv480p720x480.dimensions(), (720, 480));
    assert_eq!(Resolution::Dtv480p720x480.min_depth(), FramebufferDepth::Bit16);
    assert!(Resolution::Dtv480p720x480.is_widescreen());
}
