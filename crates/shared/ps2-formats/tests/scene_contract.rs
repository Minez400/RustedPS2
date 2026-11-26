use core::mem::{align_of, size_of};
use ps2_formats::{
    fnv1a_64, FormatError, Ps2SceneEntity, Ps2SceneHeader, Ps2SceneLight, Rgba32, MAGIC_PS2SCENE,
};

#[test]
fn ps2scene_binary_records_maintain_alignment_and_round_trip() {
    assert_eq!(size_of::<Ps2SceneHeader>(), Ps2SceneHeader::SIZE);
    assert_eq!(size_of::<Ps2SceneEntity>(), Ps2SceneEntity::SIZE);
    assert_eq!(align_of::<Ps2SceneEntity>(), 16);
    assert_eq!(size_of::<Ps2SceneLight>(), Ps2SceneLight::SIZE);
    assert_eq!(align_of::<Ps2SceneLight>(), 16);

    let header = Ps2SceneHeader::new(4, 2, Rgba32::new(12, 20, 40, 0x80), [0.2, 0.25, 0.3]);
    assert_eq!(header.magic, MAGIC_PS2SCENE);
    let h_bytes = header.to_le_bytes();
    assert_eq!(Ps2SceneHeader::from_le_bytes(&h_bytes).unwrap(), header);

    let mut bad_magic = h_bytes;
    bad_magic[0] = b'X';
    assert_eq!(
        Ps2SceneHeader::from_le_bytes(&bad_magic),
        Err(FormatError::InvalidMagic)
    );

    let entity = Ps2SceneEntity {
        id: 7,
        flags: 1,
        mesh_hash: fnv1a_64("hero.ps2mesh"),
        tex_hash: fnv1a_64("hero.ps2tex"),
        tint: Rgba32::new(255, 220, 200, 0x80),
        pad0: 0,
        position: [1.5, 2.0, -4.5],
        rot_x: 0.25,
        rot_y: 1.5,
        rot_z: -0.1,
        scale_uniform: 1.25,
        bounding_radius: 1.8,
    };
    let e_bytes = entity.to_le_bytes();
    assert_eq!(Ps2SceneEntity::from_le_bytes(&e_bytes).unwrap(), entity);

    let light = Ps2SceneLight::new([0.4, 0.8, 0.4], 1.0, Rgba32::WHITE);
    let l_bytes = light.to_le_bytes();
    assert_eq!(Ps2SceneLight::from_le_bytes(&l_bytes).unwrap(), light);
}
