use ps2_io::archive::{ArchiveError, ArchiveKind, MountedArchive, TarReader, ZipStoreReader};
use ps2_io::fileio::SliceReader;
use ps2_io::mc_icon::{ascii_to_sjis_title, write_cube_icon, McIconSys, McIconType};
use ps2_io::mc_rpc::{
    mc_rpc_opcode, McDateTime, McDescParam, McDirEntry, McEndParamNew, McEndParamOld,
    McNameParam, McRpcOp, McRpcStat, McServerKind, MCSERV_RPC_ID, XFROM_RPC_ID,
};

#[test]
fn mcserv_rpc_ids_opcodes_and_struct_layouts_match_ps2sdk() {
    assert_eq!(MCSERV_RPC_ID, 0x8000_0400);
    assert_eq!(XFROM_RPC_ID, 0x8000_0480);

    // Old MCSERV (ps2sdk libmc.c mcRpcCmd[0])
    assert_eq!(mc_rpc_opcode(McServerKind::OldMc, McRpcOp::Init), 0x70);
    assert_eq!(mc_rpc_opcode(McServerKind::OldMc, McRpcOp::Open), 0x71);
    assert_eq!(mc_rpc_opcode(McServerKind::OldMc, McRpcOp::Close), 0x72);
    assert_eq!(mc_rpc_opcode(McServerKind::OldMc, McRpcOp::Read), 0x73);
    assert_eq!(mc_rpc_opcode(McServerKind::OldMc, McRpcOp::Write), 0x74);
    assert_eq!(mc_rpc_opcode(McServerKind::OldMc, McRpcOp::Seek), 0x75);
    assert_eq!(mc_rpc_opcode(McServerKind::OldMc, McRpcOp::GetDir), 0x76);
    assert_eq!(mc_rpc_opcode(McServerKind::OldMc, McRpcOp::Format), 0x77);
    assert_eq!(mc_rpc_opcode(McServerKind::OldMc, McRpcOp::GetInfo), 0x78);
    assert_eq!(mc_rpc_opcode(McServerKind::OldMc, McRpcOp::Delete), 0x79);
    assert_eq!(mc_rpc_opcode(McServerKind::OldMc, McRpcOp::Flush), 0x7A);
    assert_eq!(mc_rpc_opcode(McServerKind::OldMc, McRpcOp::ChDir), 0x7B);

    // XMCSERV (ps2sdk libmc.c mcRpcCmd[1])
    assert_eq!(mc_rpc_opcode(McServerKind::XMc, McRpcOp::Init), 0xFE);
    assert_eq!(mc_rpc_opcode(McServerKind::XMc, McRpcOp::GetInfo), 0x01);
    assert_eq!(mc_rpc_opcode(McServerKind::XMc, McRpcOp::Open), 0x02);
    assert_eq!(mc_rpc_opcode(McServerKind::XMc, McRpcOp::GetDir), 0x0D);
    assert_eq!(mc_rpc_opcode(McServerKind::XMc, McRpcOp::Delete), 0x0F);
    assert_eq!(mc_rpc_opcode(McServerKind::XMc, McRpcOp::Format), 0x10);

    // Exact ABI sizes
    assert_eq!(core::mem::size_of::<McDateTime>(), 8);
    assert_eq!(core::mem::size_of::<McDirEntry>(), 64);
    assert_eq!(core::mem::align_of::<McDirEntry>(), 64);
    assert_eq!(core::mem::size_of::<McDescParam>(), 48);
    assert_eq!(core::mem::size_of::<McNameParam>(), 1044);
    assert_eq!(core::mem::size_of::<McEndParamOld>(), 64);
    assert_eq!(core::mem::size_of::<McEndParamNew>(), 192);
    assert_eq!(core::mem::size_of::<McRpcStat>(), 12);
}

#[test]
fn icon_sys_and_3d_ico_encode_to_osdsys_format() {
    let mut icon = McIconSys::new("RustedPS2\nSave Slot 1", "icon.ico");
    icon.icon_type = McIconType::SavedData;
    assert_eq!(icon.nl_offset, 18); // "RustedPS2" = 9 UTF-16/SJIS chars = 18 bytes

    let mut sjis = [0u16; 34];
    let chars = ascii_to_sjis_title("PS2 A-1!", &mut sjis);
    assert_eq!(chars, 8);
    // ' ' -> 0x4081 LE bytes [0x81, 0x40]
    assert_eq!(sjis[3], 0x4081);

    let bytes = icon.to_bytes();
    assert_eq!(bytes.len(), 964);
    assert_eq!(&bytes[0..4], b"PS2D");
    let decoded = McIconSys::from_bytes(&bytes).expect("valid icon.sys");
    assert_eq!(decoded.nl_offset, 18);
    assert_eq!(decoded.view_name(), "icon.ico");

    // 3D cube .ico file: header (20) + 36 vertices * (8+8+8) + anim_hdr (20) + 128*128*2 tex
    let mut ico_buf = [0u8; 20 + 36 * 24 + 20 + 128 * 128 * 2];
    let written = write_cube_icon([32, 180, 255, 255], None, &mut ico_buf).expect("write cube ico");
    assert_eq!(written, ico_buf.len());
    assert_eq!(u32::from_le_bytes(ico_buf[0..4].try_into().unwrap()), 0x0001_0000);
    assert_eq!(u32::from_le_bytes(ico_buf[8..12].try_into().unwrap()), 0x07);
    assert_eq!(u32::from_le_bytes(ico_buf[12..16].try_into().unwrap()), 0x3F80_0000);
    assert_eq!(u32::from_le_bytes(ico_buf[16..20].try_into().unwrap()), 36);
}

fn build_test_tar(entries: &[(&str, &[u8])]) -> [u8; 4096] {
    let mut buf = [0u8; 4096];
    let mut cursor = 0usize;
    for &(name, data) in entries {
        let hdr = &mut buf[cursor..cursor + 512];
        let nb = name.as_bytes();
        hdr[..nb.len()].copy_from_slice(nb);
        // mode
        hdr[100..108].copy_from_slice(b"0000644\0");
        hdr[108..116].copy_from_slice(b"0000000\0");
        hdr[116..124].copy_from_slice(b"0000000\0");
        // octal size (11 digits + nul)
        let mut sz = data.len();
        for i in (0..11).rev() {
            hdr[124 + i] = b'0' + ((sz & 7) as u8);
            sz >>= 3;
        }
        hdr[135] = 0;
        hdr[136..148].copy_from_slice(b"00000000000\0");
        hdr[148..156].copy_from_slice(b"        ");
        hdr[156] = b'0';
        hdr[257..263].copy_from_slice(b"ustar\0");
        hdr[263..265].copy_from_slice(b"00");
        let sum: u32 = hdr.iter().map(|&b| b as u32).sum();
        let mut s = sum;
        for i in (0..6).rev() {
            hdr[148 + i] = b'0' + ((s & 7) as u8);
            s >>= 3;
        }
        hdr[154] = 0;
        hdr[155] = b' ';
        cursor += 512;
        buf[cursor..cursor + data.len()].copy_from_slice(data);
        cursor += data.len().next_multiple_of(512);
    }
    buf
}

fn build_test_zip_store(entries: &[(&str, &[u8], u16)]) -> ([u8; 1024], usize) {
    let mut buf = [0u8; 1024];
    let mut cur = 0usize;
    let mut local_offsets = [0u32; 8];
    for (idx, &(name, data, method)) in entries.iter().enumerate() {
        local_offsets[idx] = cur as u32;
        let nb = name.as_bytes();
        buf[cur..cur + 4].copy_from_slice(&0x0403_4B50u32.to_le_bytes());
        buf[cur + 4..cur + 6].copy_from_slice(&20u16.to_le_bytes());
        buf[cur + 8..cur + 10].copy_from_slice(&method.to_le_bytes());
        buf[cur + 18..cur + 22].copy_from_slice(&(data.len() as u32).to_le_bytes());
        buf[cur + 22..cur + 26].copy_from_slice(&(data.len() as u32).to_le_bytes());
        buf[cur + 26..cur + 28].copy_from_slice(&(nb.len() as u16).to_le_bytes());
        buf[cur + 30..cur + 30 + nb.len()].copy_from_slice(nb);
        cur += 30 + nb.len();
        buf[cur..cur + data.len()].copy_from_slice(data);
        cur += data.len();
    }
    let cd_start = cur as u32;
    for (idx, &(name, data, method)) in entries.iter().enumerate() {
        let nb = name.as_bytes();
        buf[cur..cur + 4].copy_from_slice(&0x0201_4B50u32.to_le_bytes());
        buf[cur + 4..cur + 6].copy_from_slice(&20u16.to_le_bytes());
        buf[cur + 6..cur + 8].copy_from_slice(&20u16.to_le_bytes());
        buf[cur + 10..cur + 12].copy_from_slice(&method.to_le_bytes());
        buf[cur + 16..cur + 20].copy_from_slice(&ps2_io::deflate::crc32(data).to_le_bytes());
        buf[cur + 20..cur + 24].copy_from_slice(&(data.len() as u32).to_le_bytes());
        buf[cur + 24..cur + 28].copy_from_slice(&(data.len() as u32).to_le_bytes());
        buf[cur + 28..cur + 30].copy_from_slice(&(nb.len() as u16).to_le_bytes());
        buf[cur + 42..cur + 46].copy_from_slice(&local_offsets[idx].to_le_bytes());
        buf[cur + 46..cur + 46 + nb.len()].copy_from_slice(nb);
        cur += 46 + nb.len();
    }
    let cd_size = (cur as u32) - cd_start;
    buf[cur..cur + 4].copy_from_slice(&0x0605_4B50u32.to_le_bytes());
    buf[cur + 8..cur + 10].copy_from_slice(&(entries.len() as u16).to_le_bytes());
    buf[cur + 10..cur + 12].copy_from_slice(&(entries.len() as u16).to_le_bytes());
    buf[cur + 12..cur + 16].copy_from_slice(&cd_size.to_le_bytes());
    buf[cur + 16..cur + 20].copy_from_slice(&cd_start.to_le_bytes());
    (buf, cur + 22)
}

#[test]
fn streaming_tar_zip_store_and_unified_archive_read_entries_zero_alloc() {
    let tar_bytes = build_test_tar(&[
        ("assets/hello.txt", b"Ola Playstation 2!"),
        ("scripts/cfg.ini", b"ram=128mb\n"),
    ]);
    let mut tar_reader = SliceReader::new(&tar_bytes);
    let tar = TarReader::<16>::open(&mut tar_reader).expect("open tar");
    assert_eq!(tar.len(), 2);

    let mut out = [0u8; 64];
    let n = tar
        .read_entry(&mut tar_reader, "assets/hello.txt", &mut out)
        .expect("read tar entry");
    assert_eq!(&out[..n], b"Ola Playstation 2!");

    let (zip_buf, zip_len) = build_test_zip_store(&[
        ("data/pal.bin", b"RGBA16", 0),
        ("data/deflated.bin", b"XYZ", 8),
    ]);
    let zip_bytes = &zip_buf[..zip_len];
    let mut zip_reader = SliceReader::new(zip_bytes);
    let zip = ZipStoreReader::<16>::open(&mut zip_reader, zip_len as u64).expect("open zip");
    assert_eq!(zip.len(), 2);

    let mut archived = MountedArchive::<SliceReader<'_>, 16>::mount_zip(zip_reader, zip_len as u64)
        .expect("mount unified zip");
    assert_eq!(archived.kind(), ArchiveKind::ZipStore);
    let zn = archived.read("data/pal.bin", &mut out).expect("read stored zip");
    assert_eq!(&out[..zn], b"RGBA16");
    assert_eq!(
        archived.read("data/deflated.bin", &mut out),
        Err(ArchiveError::UnsupportedCompression)
    );

    // Corrupted payload byte must be caught by CRC-32 verification.
    let mut bad_zip = zip_buf;
    let data_pos = bad_zip[..zip_len]
        .windows(6)
        .position(|w| w == b"RGBA16")
        .expect("locate stored payload");
    bad_zip[data_pos] ^= 0xFF;
    let bad_reader = SliceReader::new(&bad_zip[..zip_len]);
    let mut bad_arch =
        MountedArchive::<SliceReader<'_>, 16>::mount_zip(bad_reader, zip_len as u64).expect("open");
    assert_eq!(
        bad_arch.read("data/pal.bin", &mut out),
        Err(ArchiveError::InvalidHeader)
    );
}
