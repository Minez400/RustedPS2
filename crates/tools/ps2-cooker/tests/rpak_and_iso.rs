use ps2_cooker::iso::{build_ps2_iso, extract_iso_root_file, format_system_cnf, IsoFile, Ps2IsoConfig, Ps2VideoStandard};
use ps2_cooker::rpak::{pack_rpak, read_rpak_entry, RpakInput};
use ps2_formats::{fnv1a_64, AssetKind, DVD_SECTOR_BYTES};

#[test]
fn rpak_aligns_every_asset_to_2048_byte_dvd_sectors_and_reads_by_hash() {
    let mesh_bytes = vec![0xAAu8; 300];
    let tex_bytes = vec![0x55u8; 3000];
    let archive = pack_rpak(&[
        RpakInput {
            virtual_path: "meshes/cube.ps2mesh".into(),
            kind: AssetKind::Mesh,
            data: mesh_bytes.clone(),
        },
        RpakInput {
            virtual_path: "textures/checker.ps2tex".into(),
            kind: AssetKind::Texture,
            data: tex_bytes.clone(),
        },
    ])
    .expect("pack rpak");

    assert_eq!(archive.len() % (DVD_SECTOR_BYTES as usize), 0);

    let (m_entry, m_slice) =
        read_rpak_entry(&archive, fnv1a_64("meshes/cube.ps2mesh")).expect("find mesh");
    assert_eq!(m_entry.offset_bytes % DVD_SECTOR_BYTES, 0);
    assert_eq!(m_slice, mesh_bytes.as_slice());

    let (t_entry, t_slice) =
        read_rpak_entry(&archive, fnv1a_64("textures/checker.ps2tex")).expect("find tex");
    assert_eq!(t_entry.offset_bytes % DVD_SECTOR_BYTES, 0);
    assert_eq!(t_slice, tex_bytes.as_slice());
}

#[test]
fn ps2_iso_builder_generates_valid_bootable_iso9660_with_system_cnf_and_elf() {
    let cnf = format_system_cnf("CUBE3D.ELF", Ps2VideoStandard::Ntsc, "1.00");
    assert_eq!(
        cnf,
        "BOOT2 = cdrom0:\\CUBE3D.ELF;1\r\nVER = 1.00\r\nVMODE = NTSC\r\n"
    );

    let fake_elf = vec![0x7F, b'E', b'L', b'F', 1, 1, 1, 0, 0xDE, 0xAD, 0xBE, 0xEF];
    let fake_rpak = vec![b'R', b'P', b'A', b'K', 1, 0, 0, 0];

    let iso = build_ps2_iso(
        &Ps2IsoConfig {
            volume_id: "RUSTEDPS2_DEMO".into(),
            boot_elf_name: "CUBE3D.ELF".into(),
            boot_elf_bytes: fake_elf.clone(),
            video_standard: Ps2VideoStandard::Ntsc,
            version: "1.00".into(),
        },
        &[IsoFile {
            iso_name: "ASSETS.RPAK".into(),
            data: fake_rpak.clone(),
        }],
    )
    .expect("build bootable ps2 iso");

    // Must be a multiple of 2048-byte ISO9660 sectors
    assert_eq!(iso.len() % 2048, 0);
    // Sector 16 PVD magic = "\x01CD001\x01", System ID = "PLAYSTATION"
    let pvd = &iso[16 * 2048..17 * 2048];
    assert_eq!(&pvd[0..7], b"\x01CD001\x01");
    assert!(pvd[8..40].starts_with(b"PLAYSTATION"));
    // Sector 17 Terminator = "\xFFCD001\x01"
    let term = &iso[17 * 2048..18 * 2048];
    assert_eq!(&term[0..7], b"\xFFCD001\x01");

    // Extract files directly from the ISO9660 root directory and verify byte-for-byte match!
    let extracted_cnf = extract_iso_root_file(&iso, "SYSTEM.CNF;1").expect("SYSTEM.CNF");
    assert_eq!(extracted_cnf, cnf.as_bytes());
    let extracted_elf = extract_iso_root_file(&iso, "CUBE3D.ELF;1").expect("CUBE3D.ELF");
    assert_eq!(extracted_elf, fake_elf.as_slice());
    let extracted_rpak = extract_iso_root_file(&iso, "ASSETS.RPAK;1").expect("ASSETS.RPAK");
    assert_eq!(extracted_rpak, fake_rpak.as_slice());
}
