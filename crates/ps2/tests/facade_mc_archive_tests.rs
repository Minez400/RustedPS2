use ps2::archive::{ArchiveError, ArchiveKind};
use ps2::mc::{McIconSys, McIconType};

#[test]
fn ps2_facade_exposes_mc_icons_and_archive_types() {
    let mut sys = McIconSys::new("RustedPS2", "save.ico");
    sys.icon_type = McIconType::SavedData;
    assert_eq!(sys.to_bytes()[0..4], *b"PS2D");
    assert_ne!(ArchiveKind::Tar, ArchiveKind::ZipStore);
    let _ = ArchiveError::NotFound;
}
