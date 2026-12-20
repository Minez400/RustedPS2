use ps2_io::mc::{decode_save_packet, encode_save_packet, format_mc_save_path, McError, SaveSlotHeader};

#[test]
fn memory_card_formats_paths_and_detects_save_corruption() {
    let mut path_buf = [0u8; 64];
    let p = format_mc_save_path(0, "SLUS_999.00", "save0.bin", &mut path_buf)
        .expect("format mc0 path");
    assert_eq!(p, "mc0:/SLUS_999.00/save0.bin");

    let mut packet_buf = [0u8; 128];
    let payload = [42u8, 7, 99, 13, 255, 0, 12];
    let encoded = encode_save_packet(3, &payload, &mut packet_buf).expect("encode save");
    assert_eq!(encoded.len(), SaveSlotHeader::SIZE + payload.len());

    let (gen, decoded) = decode_save_packet(encoded).expect("decode valid save");
    assert_eq!(gen, 3);
    assert_eq!(decoded, &payload);

    // Corrupcao de 1 bit no payload deve falhar no checksum!
    let mut corrupted = [0u8; 128];
    corrupted[..encoded.len()].copy_from_slice(encoded);
    corrupted[SaveSlotHeader::SIZE + 2] ^= 0x01;
    assert_eq!(
        decode_save_packet(&corrupted[..encoded.len()]),
        Err(McError::ChecksumMismatch)
    );
}

#[test]
fn mc_icon_sys_nl_offset_ignores_carriage_return_in_crlf_titles() {
    use ps2_io::mc_icon::McIconSys;

    let lf = McIconSys::new("LINE1\nLINE2", "icon.ico");
    let crlf = McIconSys::new("LINE1\r\nLINE2", "icon.ico");
    assert_eq!(lf.nl_offset, 10);
    assert_eq!(crlf.nl_offset, 10);
}
