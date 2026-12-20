use core::mem::{align_of, size_of};
use ps2_formats::{fnv1a_64, AssetKind, RpakEntry, RpakHeader, DVD_SECTOR_BYTES};
use ps2_io::fileio::{
    FioDreadArg, FioFn, FioGetstatArg, FioLseekArg, FioOpenArg, FioReadArg, FioReadData,
    FioWriteArg, IoDirent, IoStat, OpenFlags, SeekFrom,
};
use ps2_io::iop::{
    format_udnl_reboot_args, IopManager, LfModuleBufferLoadArg, SifCmdResetData,
    DEFAULT_CORE_IRX_PATHS,
};
use ps2_io::rpak_stream::{RpakStreamIndex, SliceSeekReader};
use ps2_io::usb_mass::{UsbIrxBundle, UsbMassStatus, USB_LEGACY_CANDIDATES};
use ps2_io::vfs::{format_ps2_path, MountPoint, VfsError};

#[test]
fn fio_and_iop_rpc_structs_match_ps2sdk_abi() {
    assert_eq!(FioFn::Open as i32, 0);
    assert_eq!(FioFn::Close as i32, 1);
    assert_eq!(FioFn::Read as i32, 2);
    assert_eq!(FioFn::Write as i32, 3);
    assert_eq!(FioFn::Lseek as i32, 4);
    assert_eq!(FioFn::Dopen as i32, 9);
    assert_eq!(FioFn::Dclose as i32, 10);
    assert_eq!(FioFn::Dread as i32, 11);
    assert_eq!(FioFn::Getstat as i32, 12);

    assert_eq!(OpenFlags::RDONLY.bits(), 0x0001);
    assert_eq!(OpenFlags::WRONLY.bits(), 0x0002);
    assert_eq!(OpenFlags::RDWR.bits(), 0x0003);
    assert_eq!(OpenFlags::CREAT.bits(), 0x0200);
    assert_eq!(OpenFlags::TRUNC.bits(), 0x0400);

    assert_eq!(align_of::<FioOpenArg>(), 16);
    assert_eq!(size_of::<FioOpenArg>(), 272);
    assert_eq!(align_of::<FioReadArg>(), 16);
    assert_eq!(size_of::<FioReadArg>(), 16);
    assert_eq!(size_of::<FioReadData>(), 48);
    assert_eq!(align_of::<FioWriteArg>(), 16);
    assert_eq!(size_of::<FioWriteArg>(), 32);
    assert_eq!(align_of::<FioLseekArg>(), 16);
    assert_eq!(size_of::<FioLseekArg>(), 16);
    assert_eq!(align_of::<FioDreadArg>(), 16);
    assert_eq!(size_of::<FioDreadArg>(), 16);
    assert_eq!(align_of::<FioGetstatArg>(), 16);
    assert_eq!(size_of::<FioGetstatArg>(), 272);
    assert_eq!(size_of::<IoStat>(), 40);
    assert_eq!(size_of::<IoDirent>(), 300);

    assert_eq!(align_of::<SifCmdResetData>(), 64);
    assert_eq!(size_of::<SifCmdResetData>(), 128);
    assert_eq!(align_of::<LfModuleBufferLoadArg>(), 16);
    assert_eq!(size_of::<LfModuleBufferLoadArg>(), 512);

    assert_eq!(SeekFrom::Set(12).to_whence_and_offset(), (0, 12));
    assert_eq!(SeekFrom::Current(-4).to_whence_and_offset(), (1, -4));
    assert_eq!(SeekFrom::End(0).to_whence_and_offset(), (2, 0));
}

#[test]
fn iop_manager_tracks_modules_and_formats_udnl_reboot() {
    let mut mgr = IopManager::new();
    assert_eq!(mgr.reboot_count(), 0);
    assert!(!mgr.is_module_loaded("padman"));

    mgr.record_module_loaded("sio2man", 1);
    mgr.record_module_loaded("padman", 2);
    assert!(mgr.is_module_loaded("padman"));
    assert_eq!(mgr.loaded_count(), 2);

    let mut arg_buf = [0u8; 80];
    let len = format_udnl_reboot_args("cdrom0:\\IOPRP300.IMG;1", &mut arg_buf)
        .expect("udnl arg fits");
    assert_eq!(&arg_buf[..len], b"rom0:UDNL cdrom0:\\IOPRP300.IMG;1");

    // Recording a simulated reboot clears previously active IOP modules and bumps epoch.
    mgr.mark_rebooted();
    assert_eq!(mgr.reboot_count(), 1);
    assert_eq!(mgr.loaded_count(), 0);
    assert!(!mgr.is_module_loaded("padman"));
    assert!(DEFAULT_CORE_IRX_PATHS.contains(&"rom0:SIO2MAN"));
}

#[test]
fn rpak_stream_reader_streams_entries_with_small_sector_buffer() {
    let payload_a = b"AUDIO_STREAM_PAYLOAD_ZERO_COPY_0123456789ABCDEF";
    let payload_b = b"TEXTURE_PAYLOAD_STREAMED_IN_CHUNKS";
    let sector = DVD_SECTOR_BYTES as usize;
    let mut archive = vec![0u8; sector * 3];

    let header = RpakHeader::new(2, DVD_SECTOR_BYTES);
    archive[0..RpakHeader::SIZE].copy_from_slice(&header.to_le_bytes());

    let entry_a = RpakEntry::new(
        fnv1a_64("audio/bgm.vag"),
        DVD_SECTOR_BYTES,
        payload_a.len() as u32,
        AssetKind::AudioVag,
    );
    let entry_b = RpakEntry::new(
        fnv1a_64("tex/hud.ps2tex"),
        DVD_SECTOR_BYTES * 2,
        payload_b.len() as u32,
        AssetKind::Texture,
    );
    archive[RpakHeader::SIZE..RpakHeader::SIZE + RpakEntry::SIZE]
        .copy_from_slice(&entry_a.to_le_bytes());
    archive[RpakHeader::SIZE + RpakEntry::SIZE..RpakHeader::SIZE + RpakEntry::SIZE * 2]
        .copy_from_slice(&entry_b.to_le_bytes());
    archive[sector..sector + payload_a.len()].copy_from_slice(payload_a);
    archive[sector * 2..sector * 2 + payload_b.len()].copy_from_slice(payload_b);

    let mut reader = SliceSeekReader::new(&archive);
    let index = RpakStreamIndex::<16>::open(&mut reader).expect("open streamed rpak index");
    assert_eq!(index.entry_count(), 2);

    let meta = index.find_by_name("audio/bgm.vag").expect("find bgm.vag");
    let mut chunk = [0u8; 16];
    let n1 = index
        .read_entry_chunk(&mut reader, meta, 6, &mut chunk)
        .expect("read chunk");
    assert_eq!(n1, 16);
    assert_eq!(&chunk, &payload_a[6..22]);

    let meta_b = index
        .find_by_name("tex/hud.ps2tex")
        .expect("find hud.ps2tex");
    let mut out_b = [0u8; 64];
    let total = index
        .read_entry_into(&mut reader, meta_b, &mut out_b)
        .expect("read full entry");
    assert_eq!(total, payload_b.len());
    assert_eq!(&out_b[..total], payload_b);

    assert_eq!(index.find_by_name("missing.bin"), Err(VfsError::AssetNotFound));
}

#[test]
fn mass_mount_normalizes_fat_root_and_usb_irx_bundle_tracks_sources() {
    let mut buf = [0u8; 64];
    assert_eq!(
        format_ps2_path(MountPoint::Mass, "", &mut buf).unwrap(),
        "mass:/"
    );
    assert_eq!(
        format_ps2_path(MountPoint::Mass, "/SAVES/icon.sys", &mut buf).unwrap(),
        "mass:/SAVES/icon.sys"
    );
    assert_eq!(
        format_ps2_path(MountPoint::Mass, "ELF/BOOT.ELF", &mut buf).unwrap(),
        "mass:/ELF/BOOT.ELF"
    );

    let bundle = UsbIrxBundle::EMPTY;
    assert!(!bundle.has_embedded_legacy());
    assert!(!bundle.has_embedded_bdm());
    assert!(USB_LEGACY_CANDIDATES
        .iter()
        .any(|(u, h)| *u == "host:usbd.irx" && *h == "host:usbhdfsd.irx"));
    assert_ne!(UsbMassStatus::Mounted, UsbMassStatus::DriversMissing);
}
