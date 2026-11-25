use core::mem::{align_of, size_of};
use ps2_formats::{
    Align16, FormatError, PixelStorageMode, Ps2MeshHeader, Ps2TexHeader, Qword, Rgba32, RpakHeader,
    FORMAT_VERSION, MAGIC_PS2MESH, MAGIC_PS2TEX, MAGIC_RPAK,
};

#[test]
fn qword_and_align16_enforce_16_byte_dma_alignment() {
    assert_eq!(size_of::<Qword>(), 16);
    assert_eq!(align_of::<Qword>(), 16);

    let q = Qword::from_u64_pair(0x1122_3344_5566_7788, 0x99AA_BBCC_DDEE_FF00);
    assert_eq!(q.lo(), 0x1122_3344_5566_7788);
    assert_eq!(q.hi(), 0x99AA_BBCC_DDEE_FF00);

    let aligned = Align16::new(42u32);
    assert_eq!(align_of::<Align16<u32>>(), 16);
    assert_eq!(*aligned.get(), 42);
}

#[test]
fn rgba32_packs_gs_bgcolor_and_rgbaq_consistently() {
    let color = Rgba32::new(0x12, 0x34, 0x56, 0x80);
    // GS BGCOLOR register: R[7:0], G[15:8], B[23:16]
    assert_eq!(color.to_gs_bgcolor(), 0x0056_3412);
    // GS RGBAQ: R[7:0], G[15:8], B[23:16], A[31:24], Q(1.0f32 = 0x3F800000)[63:32]
    assert_eq!(color.to_gs_rgbaq(1.0), 0x3F80_0000_8056_3412);
}

#[test]
fn binary_headers_round_trip_and_reject_corrupt_magic_or_version() {
    assert_eq!(align_of::<RpakHeader>(), 16);
    assert_eq!(size_of::<RpakHeader>() % 16, 0);
    assert_eq!(align_of::<Ps2MeshHeader>(), 16);
    assert_eq!(size_of::<Ps2MeshHeader>() % 16, 0);
    assert_eq!(align_of::<Ps2TexHeader>(), 16);
    assert_eq!(size_of::<Ps2TexHeader>() % 16, 0);

    let rpak = RpakHeader::new(12, 2048);
    assert_eq!(rpak.magic, MAGIC_RPAK);
    assert_eq!(rpak.version, FORMAT_VERSION);
    let bytes = rpak.to_le_bytes();
    let decoded = RpakHeader::from_le_bytes(&bytes).expect("valid rpak header");
    assert_eq!(decoded, rpak);

    let mut bad_magic = bytes;
    bad_magic[0] = b'X';
    assert_eq!(
        RpakHeader::from_le_bytes(&bad_magic),
        Err(FormatError::InvalidMagic)
    );

    let mut bad_version = bytes;
    bad_version[4] = 99;
    assert_eq!(
        RpakHeader::from_le_bytes(&bad_version),
        Err(FormatError::UnsupportedVersion { found: 99, expected: FORMAT_VERSION })
    );

    let mesh = Ps2MeshHeader::new(1024, 16, 3);
    assert_eq!(mesh.magic, MAGIC_PS2MESH);
    let mesh_decoded = Ps2MeshHeader::from_le_bytes(&mesh.to_le_bytes()).expect("valid mesh");
    assert_eq!(mesh_decoded, mesh);

    let tex = Ps2TexHeader::new(256, 256, PixelStorageMode::Psmt8, true, 3);
    assert_eq!(tex.magic, MAGIC_PS2TEX);
    let tex_decoded = Ps2TexHeader::from_le_bytes(&tex.to_le_bytes()).expect("valid tex");
    assert_eq!(tex_decoded, tex);
}
