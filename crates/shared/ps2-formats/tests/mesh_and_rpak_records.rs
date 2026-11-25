use core::mem::{align_of, size_of};

use ps2_formats::rpak::{fnv1a_64, AssetKind, RpakEntry, DVD_SECTOR_BYTES};
use ps2_formats::vertex::{Ps2VertexPacked, Ps2VuChunkDesc};

#[test]
fn packed_vertex_and_vu_chunk_desc_are_16_byte_aligned_and_round_trip() {
    assert_eq!(size_of::<Ps2VertexPacked>(), 16);
    assert_eq!(align_of::<Ps2VertexPacked>(), 16);
    assert_eq!(size_of::<Ps2VuChunkDesc>(), 32);
    assert_eq!(align_of::<Ps2VuChunkDesc>(), 16);

    let v = Ps2VertexPacked::new([1024, -512, 256], [0, 127, 0], [2048, -2048], true);
    let decoded = Ps2VertexPacked::from_le_bytes(&v.to_le_bytes()).expect("vertex decode");
    assert_eq!(decoded, v);
    assert!(decoded.is_adc_skip());

    let chunk = Ps2VuChunkDesc::new(64, 72, 1, [0.0, 1.5, -2.0, 3.25]);
    let c_dec = Ps2VuChunkDesc::from_le_bytes(&chunk.to_le_bytes()).expect("chunk decode");
    assert_eq!(c_dec, chunk);
}

#[test]
fn rpak_entry_and_fnv1a_hash_are_deterministic_and_aligned() {
    assert_eq!(DVD_SECTOR_BYTES, 2048);
    assert_eq!(size_of::<RpakEntry>(), 32);
    assert_eq!(align_of::<RpakEntry>(), 16);

    let h1 = fnv1a_64("meshes/hero.ps2mesh");
    let h2 = fnv1a_64("meshes/hero.ps2mesh");
    let h3 = fnv1a_64("textures/hero.ps2tex");
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);

    let entry = RpakEntry::new(h1, 2048, 4096, AssetKind::Mesh);
    let dec = RpakEntry::from_le_bytes(&entry.to_le_bytes()).expect("rpak entry");
    assert_eq!(dec, entry);
}
