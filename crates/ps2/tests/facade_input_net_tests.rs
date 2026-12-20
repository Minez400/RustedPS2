use ps2::input::{KbdLedFlags, MouseButtons, MouseData};
use ps2::net::{Ipv4Addr, SocketAddrV4};
use ps2::pads::{has_multitap, PadButtons, PadState};

#[test]
fn ps2_facade_exposes_phase6_pads_usb_input_and_net() {
    let p = PadState::new();
    assert_eq!(p.pressure(PadButtons::CROSS), 0);
    assert!(!has_multitap(0));

    let _ = KbdLedFlags::NUM_LOCK;
    let m = MouseData::default();
    assert!(!MouseButtons::has(m.buttons, MouseButtons::LEFT));

    let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 7777);
    assert_eq!(addr.port, 7777);
}

#[test]
fn embed_irx_macros_resolve_bundled_sdk_drivers_automatically() {
    let net = ps2::embed_net_irx!("irx");
    assert!(net.has_native_stack());
    for irx in [net.rps2_dev9, net.rps2_smap, net.ps2dev9, net.netman, net.smap, net.ps2ip, net.ps2ips] {
        let bytes = irx.expect("SDK bundled network IRX must resolve automatically");
        assert!(bytes.starts_with(b"\x7FELF"), "network IRX must be a valid IOP ELF");
    }

    let native_net = ps2::embed_native_net_irx!("irx");
    assert!(native_net.has_native_stack());
    assert!(native_net.ps2dev9.is_none() && native_net.ps2ip.is_none() && native_net.ps2ips.is_none());

    let usb = ps2::embed_usb_irx!("irx");
    assert!(usb.has_embedded_bdm());
    for irx in [usb.usbd, usb.bdm, usb.bdmfs_fatfs, usb.usbmass_bd, usb.usbhdfsd] {
        let bytes = irx.expect("SDK bundled USB IRX must resolve automatically");
        assert!(bytes.starts_with(b"\x7FELF"), "USB IRX must be a valid IOP ELF");
    }

    let hdd = ps2::embed_hdd_irx!("irx");
    for irx in [
        hdd.iomanx,
        hdd.filexio,
        hdd.ps2dev9,
        hdd.ps2atad,
        hdd.ps2hdd,
        hdd.ps2fs,
        hdd.cdfs,
    ] {
        let bytes = irx.expect("SDK bundled HDD/CDFS IRX must resolve automatically");
        assert!(bytes.starts_with(b"\x7FELF"), "HDD/CDFS IRX must be a valid IOP ELF");
    }
}

#[test]
fn pad_analog_axes_reach_symmetric_bounds_and_apply_single_deadzone() {
    let mut p = PadState::new();
    p.update_synthetic(PadButtons::NONE, [192, 0], [255, 128]);
    let s = p.left_stick_with_deadzone(0.18);
    // raw 192 -> 64/127 ~= 0.503937; single deadzone 0.18 -> ~0.395045 (double deadzone would be ~0.288).
    let expected_x = ((64.0_f32 / 127.0_f32) - 0.18) / (1.0 - 0.18);
    assert!(
        (s[0] - expected_x).abs() < 1e-4,
        "expected single-pass deadzone {}, got {}",
        expected_x,
        s[0]
    );
    assert!((s[1] + 1.0).abs() < 1e-4, "raw=0 must map to -1.0, got {}", s[1]);

    ps2::__rt::run_headless_frames(ps2_engine::app::AppConfig::default(), 1, || {
        ps2::frame(|app| app.set_pad_state(0, p));
        let facade_s = ps2::prelude::pad(0).left_stick_deadzone(0.18);
        assert!((facade_s[0] - expected_x).abs() < 1e-4);
        assert!((facade_s[1] + 1.0).abs() < 1e-4);
    });
}
