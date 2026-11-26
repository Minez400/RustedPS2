use ps2_formats::{fnv1a_64, AssetKind, RpakEntry, RpakHeader, DVD_SECTOR_BYTES, MAGIC_VAGP};
use ps2_io::pad::{PadButtons, PadState, PadStatusRaw};
use ps2_io::sif::{SifCmdHeader, SifDmaTransfer, SifServerId, SIF_REG_MSCOM, SIF_REG_SMFLAG};
use ps2_io::spu2::{
    hz_to_spu2_pitch, parse_vag_header, AdsrConfig, Spu2Error, Spu2Manager, SPU2_PITCH_UNITY,
    SPU2_TOTAL_VOICES,
};
use ps2_io::vfs::{format_ps2_path, MountPoint, RpakSliceReader, VfsError};

#[test]
fn dualshock2_decodes_active_low_buttons_edges_and_analog_deadzones() {
    let mut pad = PadState::new();
    let mut raw = PadStatusRaw {
        // Press CROSS (0x4000) and UP (0x0010) in active-low hardware logic
        btns: !(PadButtons::CROSS.bits() | PadButtons::UP.bits()),
        ljoy_h: 255, // full right (+1.0)
        ljoy_v: 132, // inside deadzone -> 0.0
        ..PadStatusRaw::default()
    };

    pad.update_from_raw(&raw);
    assert!(pad.is_connected());
    assert!(pad.is_down(PadButtons::CROSS));
    assert!(pad.just_pressed(PadButtons::CROSS));
    assert!(pad.is_down(PadButtons::UP));
    assert!(!pad.is_down(PadButtons::SQUARE));

    let stick = pad.left_stick();
    assert!((stick[0] - 1.0).abs() < 1e-4);
    assert_eq!(stick[1], 0.0);

    // Next frame: hold CROSS, release UP
    raw.btns = !PadButtons::CROSS.bits();
    pad.update_from_raw(&raw);
    assert!(pad.is_down(PadButtons::CROSS));
    assert!(!pad.just_pressed(PadButtons::CROSS));
    assert!(pad.just_released(PadButtons::UP));

    pad.set_rumble(true, 180);
    assert_eq!(pad.rumble_actuators(), (true, 180));
}

#[test]
fn spu2_manages_48_voices_2mb_ram_pitch_and_vag_headers() {
    assert_eq!(hz_to_spu2_pitch(48_000), SPU2_PITCH_UNITY);
    assert_eq!(hz_to_spu2_pitch(24_000), SPU2_PITCH_UNITY / 2);

    let mut vag = [0u8; 64];
    vag[0..4].copy_from_slice(&MAGIC_VAGP);
    vag[4..8].copy_from_slice(&3u32.to_be_bytes());
    vag[12..16].copy_from_slice(&16u32.to_be_bytes());
    vag[16..20].copy_from_slice(&22_050u32.to_be_bytes());
    let info = parse_vag_header(&vag).expect("valid VAGp");
    assert_eq!(info.sample_rate, 22_050);
    assert_eq!(info.data_size, 16);

    let mut spu = Spu2Manager::new();
    let sfx = spu.alloc_sample(4096, 48_000).expect("alloc sfx");
    assert_eq!(sfx.spu2_addr % 16, 0);
    assert_eq!(sfx.pitch, 0x1000);
    spu.pin_ram_watermark();
    let free_after_pin = spu.free_ram_bytes();

    let _level_music = spu.alloc_sample(65_536, 22_050).expect("alloc music");
    assert!(spu.free_ram_bytes() < free_after_pin);
    spu.reset_level_ram();
    assert_eq!(spu.free_ram_bytes(), free_after_pin);

    for _ in 0..SPU2_TOTAL_VOICES {
        spu.acquire_voice().expect("voice available");
    }
    assert_eq!(spu.acquire_voice(), Err(Spu2Error::NoFreeVoice));

    let (adsr1, adsr2) = AdsrConfig::INSTANT_SFX.encode();
    assert_ne!(adsr1 | adsr2, 0);
}

#[test]
fn vfs_formats_cdrom_iso9660_paths_and_reads_rpak_zero_copy() {
    let mut buf = [0u8; 64];
    assert_eq!(
        format_ps2_path(MountPoint::Cdrom0, "assets/level1.rpak", &mut buf).unwrap(),
        "cdrom0:\\ASSETS\\LEVEL1.RPAK;1"
    );
    assert_eq!(
        format_ps2_path(MountPoint::Host, "hello-ps2.elf", &mut buf).unwrap(),
        "host:hello-ps2.elf"
    );

    // Construct a minimal 2-sector .rpak in memory and verify zero-copy #![no_std] lookup
    let payload = b"RUSTEDPS2_ASSET_PAYLOAD";
    let sector = DVD_SECTOR_BYTES as usize;
    let mut archive = vec![0u8; sector * 2];
    let header = RpakHeader::new(1, DVD_SECTOR_BYTES);
    archive[0..RpakHeader::SIZE].copy_from_slice(&header.to_le_bytes());
    let entry = RpakEntry::new(
        fnv1a_64("level1.ps2scene"),
        DVD_SECTOR_BYTES,
        payload.len() as u32,
        AssetKind::Scene,
    );
    archive[RpakHeader::SIZE..RpakHeader::SIZE + RpakEntry::SIZE]
        .copy_from_slice(&entry.to_le_bytes());
    archive[sector..sector + payload.len()].copy_from_slice(payload);

    let reader = RpakSliceReader::parse(&archive).expect("valid rpak");
    assert_eq!(reader.entry_count(), 1);
    let (slice, found) = reader.find_by_name("level1.ps2scene").expect("found");
    assert_eq!(slice, payload);
    assert_eq!(found.kind, AssetKind::Scene);
    assert_eq!(reader.find_by_name("missing.bin"), Err(VfsError::AssetNotFound));

    // Verify SIF register and transfer constants
    assert_eq!(SIF_REG_MSCOM, 0x1000_F200);
    assert_eq!(SIF_REG_SMFLAG, 0x1000_F230);
    assert_eq!(SifServerId::PadManNew as u32, 0x8000_0100);
    let xfer = SifDmaTransfer {
        src_ee_phys: 0x0010_0000,
        dst_iop_addr: 0x0008_0000,
        size_bytes: 50,
        attr: 0,
    };
    assert_eq!(xfer.aligned_qwc(), 4);
    assert_eq!(core::mem::align_of::<SifCmdHeader>(), 16);
}
