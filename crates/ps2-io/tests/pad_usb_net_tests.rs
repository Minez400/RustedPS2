use ps2_io::input_usb::{
    KbdIoctl, KbdLedFlags, KbdRawKey, KbdReadMode, MouseButtons, MouseData, MouseFn,
    KBD_DEVFILE, PS2KBD_RAWKEY_DOWN, PS2KBD_RAWKEY_UP, PS2MOUSE_BIND_RPC_ID,
};
use ps2_io::net::{
    CmdPkt, Ipv4Addr, ListenPkt, Ps2IpsFn, RecvPkt, RestsPkt, SendPkt, SockAddrIn, SocketAddrV4,
    SocketKind, SocketPkt, PS2IP_IRX_ID,
};
use ps2_io::pad::{PadButtons, PadState, PadStatusRaw};
use ps2_io::pad_ext::{
    build_enter_press_mode_payload, build_pad_set_main_mode_payload, PadProto,
    MTAPSERV_GET_CONNECTION, MTAPSERV_PORT_CLOSE, MTAPSERV_PORT_OPEN,
};

#[test]
fn pad_pressure_sensitivity_and_multitap_rpcs_match_ps2sdk() {
    assert_eq!(MTAPSERV_PORT_OPEN, 0x8000_0901);
    assert_eq!(MTAPSERV_PORT_CLOSE, 0x8000_0902);
    assert_eq!(MTAPSERV_GET_CONNECTION, 0x8000_0903);

    let raw = PadStatusRaw {
        ok: 0,
        btns: !(PadButtons::CROSS.bits() | PadButtons::L2.bits()),
        cross_p: 212,
        l2_p: 144,
        ..Default::default()
    };

    let mut pad = PadState::new();
    pad.update_from_raw(&raw);
    assert!(pad.is_down(PadButtons::CROSS));
    assert_eq!(pad.pressure(PadButtons::CROSS), 212);
    assert_eq!(pad.pressure(PadButtons::L2), 144);
    assert_eq!(pad.pressure(PadButtons::TRIANGLE), 0);

    let mmode_new = build_pad_set_main_mode_payload(PadProto::New, 0, 1, 1, 3);
    assert_eq!(mmode_new.word(0), 0x06);
    assert_eq!(mmode_new.word(1), 0);
    assert_eq!(mmode_new.word(3), 1);
    assert_eq!(mmode_new.word(4), 3);

    let press_old = build_enter_press_mode_payload(PadProto::Old, 1, 2);
    assert_eq!(press_old.word(0), 0x8000_0109);
    assert_eq!(press_old.word(1), 1);
    assert_eq!(press_old.word(2), 2);
    assert_eq!(press_old.word(3), 0xFFF);
}

#[test]
fn usb_keyboard_and_mouse_structs_match_ps2sdk_abi() {
    assert_eq!(KBD_DEVFILE, "usbkbd:dev");
    assert_eq!(PS2KBD_RAWKEY_UP, 0xF0);
    assert_eq!(PS2KBD_RAWKEY_DOWN, 0xF1);
    assert_eq!(KbdReadMode::Raw as u32, 2);
    assert_eq!(KbdIoctl::SetBlockMode as i32, 8);
    assert_eq!(KbdLedFlags::CAPS_LOCK.bits(), 2);

    assert_eq!(PS2MOUSE_BIND_RPC_ID, 0x0500_C001);
    assert_eq!(MouseFn::GetVersion as i32, 0x20);
    assert_eq!(core::mem::size_of::<KbdRawKey>(), 2);
    assert_eq!(core::mem::size_of::<MouseData>(), 16);

    let md = MouseData {
        x: 320,
        y: 224,
        wheel: 1,
        buttons: MouseButtons::LEFT | MouseButtons::RIGHT_DBL,
    };
    assert!(MouseButtons::has(md.buttons, MouseButtons::LEFT));
    assert!(!MouseButtons::has(md.buttons, MouseButtons::MIDDLE));
    assert!(MouseButtons::has(md.buttons, MouseButtons::RIGHT_DBL));
}

#[test]
fn ps2ips_net_rpc_ids_sockaddr_and_ipv4_match_ps2sdk() {
    assert_eq!(PS2IP_IRX_ID, 0x0B01_25F2);
    assert_eq!(Ps2IpsFn::Accept as i32, 1);
    assert_eq!(Ps2IpsFn::Socket as i32, 10);
    assert_eq!(Ps2IpsFn::GetHostByName as i32, 19);

    assert_eq!(core::mem::size_of::<SockAddrIn>(), 16);
    assert_eq!(core::mem::size_of::<SocketPkt>(), 12);
    assert_eq!(core::mem::size_of::<ListenPkt>(), 8);
    assert_eq!(core::mem::size_of::<RecvPkt>(), 20);
    assert_eq!(core::mem::size_of::<CmdPkt>(), 24);
    assert_eq!(core::mem::size_of::<SendPkt>(), 100);
    assert_eq!(core::mem::size_of::<RestsPkt>(), 144);

    let ip = Ipv4Addr::parse("192.168.1.42").expect("parse ipv4");
    let sa = SocketAddrV4::new(ip, 8080);
    let raw = sa.to_raw();
    assert_eq!(raw.sin_family, 2);
    assert_eq!(raw.sin_port, 8080u16.to_be());
    assert_eq!(raw.sin_addr, [192, 168, 1, 42]);
    assert_eq!(SocketKind::TcpStream.sock_type(), 1);
    assert_eq!(SocketKind::UdpDatagram.sock_type(), 2);
}
