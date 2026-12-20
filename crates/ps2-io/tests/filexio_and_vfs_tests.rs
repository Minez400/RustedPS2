use core::mem::{align_of, size_of};

use ps2_io::fileio::IoStat;
use ps2_io::filexio::{
    copy_fxio_path, FileXioFn, FxioDevctlPkt, FxioDreadPkt, FxioFormatPkt, FxioMountPkt,
    FxioOpenPkt, FxioPathPkt, FxioReadPkt, FxioRestsPkt, FxioWritePkt, IoxDirent, IoxStat,
    APA_TYPE_PFS, FILEXIO_IRX_ID, FXIO_PATH_MAX, HDIOC_STATUS,
};
use ps2_io::hdd::HddIrxBundle;
use ps2_io::sif_rpc::SifRpcOtherDataPkt;
use ps2_io::vfs::{format_ps2_path, MountPoint};

#[test]
fn filexio_abi_layouts_and_opcodes_match_ps2sdk() {
    assert_eq!(FILEXIO_IRX_ID, 0x0B0B_0B00);
    assert_eq!(APA_TYPE_PFS, 0x0100);
    assert_eq!(FileXioFn::Dopen as i32, 0x01);
    assert_eq!(FileXioFn::Dread as i32, 0x02);
    assert_eq!(FileXioFn::Dclose as i32, 0x03);
    assert_eq!(FileXioFn::Mount as i32, 0x04);
    assert_eq!(FileXioFn::Umount as i32, 0x05);
    assert_eq!(FileXioFn::Open as i32, 0x09);
    assert_eq!(FileXioFn::Read as i32, 0x0B);
    assert_eq!(FileXioFn::Write as i32, 0x0C);
    assert_eq!(FileXioFn::Devctl as i32, 0x18);
    assert_eq!(FileXioFn::Mkdir as i32, 0x1D);
    assert_eq!(FileXioFn::Remove as i32, 0x1E);

    // Exact ps2sdk `iox_stat.h` / `fileXio.h` ABI sizes (EE ILP32)
    assert_eq!(size_of::<IoxStat>(), 64);
    assert_eq!(align_of::<IoxStat>(), 64);
    assert_eq!(size_of::<IoxDirent>(), 384);
    assert_eq!(align_of::<IoxDirent>(), 64);
    assert_eq!(size_of::<FxioRestsPkt>(), 144);
    assert_eq!(size_of::<FxioMountPkt>(), 1028);
    assert_eq!(size_of::<FxioPathPkt>(), 512);
    assert_eq!(size_of::<FxioOpenPkt>(), 520);
    assert_eq!(size_of::<FxioDreadPkt>(), 8);
    assert_eq!(size_of::<FxioReadPkt>(), 16);
    assert_eq!(size_of::<FxioWritePkt>(), 80);
    assert_eq!(size_of::<FxioFormatPkt>(), 1156);
    assert_eq!(core::mem::offset_of!(FxioFormatPkt, blockdev), 0x80);
    assert_eq!(core::mem::offset_of!(FxioFormatPkt, arg), 0x280);
    assert_eq!(core::mem::offset_of!(FxioFormatPkt, arglen), 0x480);
    assert_eq!(size_of::<FxioDevctlPkt>(), 4116);
    assert_eq!(core::mem::offset_of!(FxioDevctlPkt, arg), 0x800);
    assert_eq!(core::mem::offset_of!(FxioDevctlPkt, cmd), 0x1000);
    assert_eq!(core::mem::offset_of!(FxioDevctlPkt, arglen), 0x1004);
    assert_eq!(core::mem::offset_of!(FxioDevctlPkt, outbuf), 0x1008);
    assert_eq!(core::mem::offset_of!(FxioDevctlPkt, outlen), 0x100C);
    assert_eq!(core::mem::offset_of!(FxioDevctlPkt, intr_data), 0x1010);
    assert_eq!(HDIOC_STATUS, 0x4807);

    let mut path_buf = [0u8; FXIO_PATH_MAX];
    assert!(copy_fxio_path("pfs0:/BOOT/BOOT.ELF", &mut path_buf));
    assert_eq!(&path_buf[..19], b"pfs0:/BOOT/BOOT.ELF");
    assert_eq!(path_buf[19], 0);
}

#[test]
fn vfs_mount_points_format_hdd_pfs_cdfs_and_cdrom0_cleanly() {
    let mut buf = [0u8; 64];
    assert_eq!(
        format_ps2_path(MountPoint::Hdd0, "+OPL", &mut buf).unwrap(),
        "hdd0:+OPL"
    );
    assert_eq!(
        format_ps2_path(MountPoint::Pfs0, "/APPS/LAUNCH.ELF", &mut buf).unwrap(),
        "pfs0:/APPS/LAUNCH.ELF"
    );
    assert_eq!(
        format_ps2_path(MountPoint::Cdfs, "SYSTEM.CNF", &mut buf).unwrap(),
        "cdfs:/SYSTEM.CNF"
    );
    // Root directory open on cdrom0: must NOT append `;1`.
    assert_eq!(
        format_ps2_path(MountPoint::Cdrom0, "", &mut buf).unwrap(),
        "cdrom0:\\"
    );
    assert_eq!(
        format_ps2_path(MountPoint::Cdrom0, "assets/test.bin", &mut buf).unwrap(),
        "cdrom0:\\ASSETS\\TEST.BIN;1"
    );
    assert!(HddIrxBundle::EMPTY.ps2hdd.is_none());
}

#[test]
fn iostat_and_ioxstat_detect_both_ioman_and_iomanx_dir_flags() {
    // Legacy `FILEIO` / PCSX2 HostFS (`FIO_SO_IFDIR = 0x0020`, `FIO_SO_IFREG = 0x0010`)
    assert!(IoStat {
        mode: IoStat::SO_MODE_DIR,
        ..IoStat::default()
    }
    .is_dir());
    assert!(!IoStat {
        mode: IoStat::SO_MODE_REG,
        ..IoStat::default()
    }
    .is_dir());

    // Modern `FILEXIO` / `iomanX` (`FIO_S_IFDIR = 0x1000`, `FIO_S_IFREG = 0x2000`)
    assert!(IoStat {
        mode: IoStat::MODE_DIR | 0x01FF,
        ..IoStat::default()
    }
    .is_dir());
    assert!(!IoStat {
        mode: IoStat::MODE_REG | 0x01FF,
        ..IoStat::default()
    }
    .is_dir());

    assert!(IoxStat {
        mode: IoxStat::SO_MODE_DIR,
        ..IoxStat::zeroed()
    }
    .is_dir());
    assert!(!IoxStat {
        mode: IoxStat::SO_MODE_REG,
        ..IoxStat::zeroed()
    }
    .is_dir());
    assert!(IoxStat {
        mode: IoxStat::MODE_DIR,
        ..IoxStat::zeroed()
    }
    .is_dir());
}

#[test]
fn sif_rpc_other_data_pkt_layout_matches_ps2sdk() {
    assert_eq!(size_of::<SifRpcOtherDataPkt>(), 48);
    assert_eq!(align_of::<SifRpcOtherDataPkt>(), 16);
}
