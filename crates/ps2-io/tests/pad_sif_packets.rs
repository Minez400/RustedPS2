use core::mem::{align_of, offset_of, size_of};

use ps2_io::pad::{PadButtons, PadState};
use ps2_io::pad_driver::{
    build_pad_init_payload, build_pad_open_payload, build_pad_set_act_align_payload,
    build_pad_set_act_dir_payload, build_pad_set_main_mode_payload, parse_pad_dma_new,
    parse_pad_dma_old, select_latest_frame_index, PadDataNew, PadDataOld, PadProto,
    PadRpcBuffer, PAD_MMODE_DUALSHOCK, PAD_MMODE_LOCK, PAD_RPCCMD_INIT, PAD_RPCCMD_OPEN_NEW,
    PAD_RPCCMD_OPEN_OLD, PAD_RPCCMD_SET_ACTDIR_NEW, PAD_RPCCMD_SET_MMODE_NEW, PAD_STATE_DISCONN,
    PAD_STATE_STABLE,
};
use ps2_io::sif::{SifCmdHeader, SifDmaTransfer};
use ps2_io::sif_rpc::{
    build_loadfile_module_arg, LoadFileModuleArg, SifRpcBindPkt, SifRpcCallPkt, SifRpcClientData,
    SifRpcHeader, SifRpcPktHeader, SifRpcRendPkt,
};

#[test]
fn sif_and_rpc_structs_match_ps2sdk_abi_sizes() {
    assert_eq!(size_of::<SifCmdHeader>(), 16);
    assert_eq!(align_of::<SifCmdHeader>(), 16);
    let hdr = SifCmdHeader::new(64, 512, 0x0012_3400, 0x8000_000A);
    assert_eq!(hdr.psize(), 64);
    assert_eq!(hdr.dsize(), 512);
    assert_eq!(hdr.dest_iop_addr, 0x0012_3400);
    assert_eq!(hdr.cid, 0x8000_000A);

    assert_eq!(size_of::<SifDmaTransfer>(), 16);
    assert_eq!(size_of::<SifRpcHeader>(), 16);
    assert_eq!(size_of::<SifRpcClientData>(), 40);
    assert_eq!(offset_of!(SifRpcPktHeader, rec_id), 16);
    assert_eq!(offset_of!(SifRpcPktHeader, pkt_addr), 20);
    assert_eq!(offset_of!(SifRpcPktHeader, rpc_id), 24);
    assert_eq!(offset_of!(SifRpcBindPkt, cd), 28);
    assert_eq!(offset_of!(SifRpcBindPkt, sid), 32);
    assert!(size_of::<SifRpcBindPkt>() <= 64);
    assert_eq!(offset_of!(SifRpcCallPkt, cd), 28);
    assert_eq!(offset_of!(SifRpcCallPkt, sd), 52);
    assert!(size_of::<SifRpcCallPkt>() <= 64);
    assert_eq!(offset_of!(SifRpcRendPkt, cd), 28);
    assert_eq!(offset_of!(SifRpcRendPkt, cbuf), 44);
    assert_eq!(size_of::<SifRpcRendPkt>(), 48);

    assert_eq!(size_of::<LoadFileModuleArg>(), 512);
    assert_eq!(align_of::<LoadFileModuleArg>(), 64);
    assert_eq!(offset_of!(LoadFileModuleArg, path), 8);
    assert_eq!(offset_of!(LoadFileModuleArg, args), 260);
}

#[test]
fn pad_dma_and_rpc_buffer_layouts_match_libpad_c() {
    assert_eq!(size_of::<PadRpcBuffer>(), 128);
    assert_eq!(align_of::<PadRpcBuffer>(), 64);

    assert_eq!(size_of::<PadDataNew>(), 128);
    assert_eq!(offset_of!(PadDataNew, data), 0);
    assert_eq!(offset_of!(PadDataNew, frame), 88);
    assert_eq!(offset_of!(PadDataNew, length), 96);
    assert_eq!(offset_of!(PadDataNew, mode_cur_id), 101);
    assert_eq!(offset_of!(PadDataNew, nr_of_actuators), 106);
    assert_eq!(offset_of!(PadDataNew, state), 112);
    assert_eq!(offset_of!(PadDataNew, req_state), 113);

    assert_eq!(size_of::<PadDataOld>(), 64);
    assert_eq!(offset_of!(PadDataOld, frame), 0);
    assert_eq!(offset_of!(PadDataOld, state), 4);
    assert_eq!(offset_of!(PadDataOld, req_state), 5);
    assert_eq!(offset_of!(PadDataOld, data), 8);
    assert_eq!(offset_of!(PadDataOld, length), 40);
}

#[test]
fn pad_rpc_payload_builders_encode_expected_words() {
    let init = build_pad_init_payload(0x0123_4580);
    assert_eq!(init.word(0), PAD_RPCCMD_INIT);
    assert_eq!(init.word(4), 0x0123_4580);

    let open_new = build_pad_open_payload(PadProto::New, 0, 0, 0x0040_0000);
    assert_eq!(open_new.word(0), PAD_RPCCMD_OPEN_NEW);
    assert_eq!(open_new.word(1), 0);
    assert_eq!(open_new.word(2), 0);
    assert_eq!(open_new.word(4), 0x0040_0000);

    let open_old = build_pad_open_payload(PadProto::Old, 1, 0, 0x0040_0200);
    assert_eq!(open_old.word(0), PAD_RPCCMD_OPEN_OLD);
    assert_eq!(open_old.word(1), 1);
    assert_eq!(open_old.word(2), 0);
    assert_eq!(open_old.word(4), 0x0040_0200);

    let mode = build_pad_set_main_mode_payload(
        PadProto::New,
        0,
        0,
        PAD_MMODE_DUALSHOCK,
        PAD_MMODE_LOCK,
    );
    assert_eq!(mode.word(0), PAD_RPCCMD_SET_MMODE_NEW);
    assert_eq!(mode.word(1), 0);
    assert_eq!(mode.word(2), 0);
    assert_eq!(mode.word(3), 1);
    assert_eq!(mode.word(4), 3);

    let act_align = build_pad_set_act_align_payload(PadProto::New, 0, 0);
    assert_eq!(&act_align.bytes[12..18], &[0x00, 0x01, 0xFF, 0xFF, 0xFF, 0xFF]);

    let rumble = build_pad_set_act_dir_payload(PadProto::New, 0, 0, true, 180);
    assert_eq!(rumble.word(0), PAD_RPCCMD_SET_ACTDIR_NEW);
    assert_eq!(rumble.bytes[12], 1);
    assert_eq!(rumble.bytes[13], 180);

    let lf = build_loadfile_module_arg("rom0:SIO2MAN", "");
    assert_eq!(lf.arg_len_or_result, 0);
    assert_eq!(&lf.path[..13], b"rom0:SIO2MAN\0");
}

#[test]
fn pad_dma_parser_picks_latest_frame_and_decodes_buttons_and_sticks() {
    assert_eq!(select_latest_frame_index(10, 11), 1);
    assert_eq!(select_latest_frame_index(12, 11), 0);
    assert_eq!(select_latest_frame_index(0xFFFF_FFFE, 1), 1);
    assert_eq!(select_latest_frame_index(2, 0xFFFF_FFFF), 0);

    let mut slots = [PadDataNew::zeroed(), PadDataNew::zeroed()];
    slots[0].frame = 5;
    slots[0].state = PAD_STATE_STABLE;
    slots[0].length = 32;
    slots[0].data[0] = 0; // ok
    slots[0].data[1] = 0x79; // DS2 analog
    slots[0].data[2] = 0xFF;
    slots[0].data[3] = 0xFF;

    // Frame 6 has CROSS + UP pressed and left stick pushed up-left
    slots[1].frame = 6;
    slots[1].state = PAD_STATE_STABLE;
    slots[1].length = 32;
    slots[1].data[0] = 0; // ok
    slots[1].data[1] = 0x79; // DS2 analog
    let btns = !(PadButtons::CROSS.bits() | PadButtons::UP.bits());
    slots[1].data[2] = (btns & 0xFF) as u8;
    slots[1].data[3] = (btns >> 8) as u8;
    slots[1].data[4] = 128; // rjoy_h
    slots[1].data[5] = 128; // rjoy_v
    slots[1].data[6] = 0;   // ljoy_h = full left (-1.0)
    slots[1].data[7] = 255; // ljoy_v = full down (+1.0)

    let raw = parse_pad_dma_new(&slots).expect("stable pad slot should yield PadStatusRaw");
    let mut pad = PadState::new();
    pad.update_from_raw(&raw);
    assert!(pad.is_connected());
    assert!(pad.is_down(PadButtons::CROSS));
    assert!(pad.is_down(PadButtons::UP));
    assert!(!pad.is_down(PadButtons::CIRCLE));
    assert!((pad.left_stick()[0] + 1.0).abs() < 0.02);
    assert!((pad.left_stick()[1] - 1.0).abs() < 0.02);

    // Digital mode (0x41, length 4) should center analog sticks rather than reading 0xFF garbage
    slots[1].frame = 7;
    slots[1].length = 4;
    slots[1].data[1] = 0x41;
    slots[1].data[6] = 0xFF;
    slots[1].data[7] = 0xFF;
    let raw_dig = parse_pad_dma_new(&slots).expect("digital mode should still decode");
    pad.update_from_raw(&raw_dig);
    assert!(pad.is_connected());
    assert_eq!(pad.left_stick(), [0.0, 0.0]);

    // Disconnected state returns None
    slots[1].frame = 8;
    slots[1].state = PAD_STATE_DISCONN;
    assert!(parse_pad_dma_new(&slots).is_none());

    // Old PADMAN DMA parser
    let mut old_slots = [PadDataOld::zeroed(), PadDataOld::zeroed()];
    old_slots[0].frame = 2;
    old_slots[0].state = PAD_STATE_STABLE;
    old_slots[0].length = 8;
    old_slots[0].data[0] = 0;
    old_slots[0].data[1] = 0x73;
    let start_low = !PadButtons::START.bits();
    old_slots[0].data[2] = (start_low & 0xFF) as u8;
    old_slots[0].data[3] = (start_low >> 8) as u8;
    old_slots[0].data[6] = 64;
    old_slots[0].data[7] = 192;
    let raw_old = parse_pad_dma_old(&old_slots).expect("old padman should decode");
    pad.update_from_raw(&raw_old);
    assert!(pad.is_connected());
    assert!(pad.is_down(PadButtons::START));
    assert!(pad.left_stick()[0] < -0.3);
}

#[test]
fn pad_radial_deadzone_analog_edges_and_pressure_f32() {
    let mut pad = PadState::new();
    // Slight drift inside 0.15 deadzone
    pad.update_synthetic(PadButtons::NONE, [136, 122], [128, 128]);
    assert_eq!(pad.left_stick_radial(), [0.0, 0.0]);

    // Diagonal corner (255, 255) must clamp radial magnitude <= 1.0
    pad.update_synthetic(PadButtons::NONE, [255, 255], [128, 128]);
    let corner = pad.left_stick_radial();
    let mag_sq = corner[0] * corner[0] + corner[1] * corner[1];
    assert!(mag_sq <= 1.001 && mag_sq > 0.98, "radial magnitude: {mag_sq}");

    // Edge trigger on analog UP: first centered, then pushed up (y=10)
    pad.update_synthetic(PadButtons::NONE, [128, 128], [128, 128]);
    assert!(!pad.analog_dir_just_pressed(PadButtons::UP));
    pad.update_synthetic(PadButtons::NONE, [128, 10], [128, 128]);
    assert!(pad.analog_dir_just_pressed(PadButtons::UP));
    // Held next frame -> no longer just_pressed
    pad.update_synthetic(PadButtons::NONE, [128, 10], [128, 128]);
    assert!(!pad.analog_dir_just_pressed(PadButtons::UP));

    // Pressure normalized 0..1
    pad.update_synthetic(PadButtons::CROSS, [128, 128], [128, 128]);
    assert!((pad.pressure_f32(PadButtons::CROSS) - 1.0).abs() < 0.01);
}

#[test]
fn pad_dma_area_array_element_stride_matches_single_slot_size() {
    use core::mem::size_of;
    let mut areas = [[PadDataNew::zeroed(), PadDataNew::zeroed()]; 2];
    let base: *mut [[PadDataNew; 2]; 2] = &raw mut areas;
    let port0 = unsafe { base.cast::<[PadDataNew; 2]>().add(0) as usize };
    let port1 = unsafe { base.cast::<[PadDataNew; 2]>().add(1) as usize };
    assert_eq!(port1 - port0, size_of::<[PadDataNew; 2]>());
    assert_eq!(port1 - port0, 256);
}
