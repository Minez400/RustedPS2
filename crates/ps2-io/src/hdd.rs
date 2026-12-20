//! PS2 Internal HDD (`hdd0:` APA + `pfs0:` PFS) & CDFS (`cdfs:`) IOP stack loader.
//!
//! Standard PS2 APA/PFS IOP module loading order:
//! `iomanX` -> `fileXio` -> `ps2dev9` -> `ps2atad` -> `ps2hdd` -> `ps2fs`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HddStatus {
    /// HDD/FILEXIO stack has not been probed yet.
    NotInitialized,
    /// Required IRX drivers (`iomanX`, `fileXio`, `ps2dev9`, `ps2atad`, `ps2hdd`, `ps2fs`) missing.
    DriversMissing,
    /// Drivers loaded, but no PS2 APA hard drive responded on DEV9.
    DeviceUnavailable,
    /// HDD detected on DEV9 (`ps2hdd` status `1`), but not yet formatted with APA.
    Unformatted,
    /// HDD APA driver is active (`hdd0:` listable via `fileXio`).
    Ready,
}

/// Optional embedded IOP IRX binaries for `FILEXIO`, HDD APA/PFS, and CDFS.
#[derive(Clone, Copy, Debug, Default)]
pub struct HddIrxBundle<'a> {
    pub iomanx: Option<&'a [u8]>,
    pub filexio: Option<&'a [u8]>,
    pub ps2dev9: Option<&'a [u8]>,
    pub ps2atad: Option<&'a [u8]>,
    pub ps2hdd: Option<&'a [u8]>,
    pub ps2fs: Option<&'a [u8]>,
    pub cdfs: Option<&'a [u8]>,
}

impl<'a> HddIrxBundle<'a> {
    pub const EMPTY: Self = Self {
        iomanx: None,
        filexio: None,
        ps2dev9: None,
        ps2atad: None,
        ps2hdd: None,
        ps2fs: None,
        cdfs: None,
    };
}

pub const HDD_IRX_PREFIXES: [&str; 6] = [
    "host:",
    "host:irx/",
    "mc0:/SYS-CONF/",
    "mc0:/BOOT/",
    "mc1:/BOOT/",
    "cdrom0:\\IRX\\",
];

#[cfg(target_arch = "mips")]
pub mod hw {
    use ps2_hal::critical::CriticalCell;
    use ps2_hal::syscall::spin_nops;

    use crate::filexio::{FXIO_MOUNT_RDWR, HDIOC_STATUS};
    use crate::filexio_hw::{
        fxio_dclose, fxio_devctl_ret, fxio_dopen, fxio_format, fxio_init, fxio_mount, fxio_umount,
    };
    use crate::iop::hw::{load_module_buffer, load_module_path};
    use crate::sif_rpc::hw::iop_reboot_count;
    use crate::vfs::VfsError;

    use super::*;

    static HDD_EPOCH: CriticalCell<u32> = CriticalCell::new(u32::MAX);
    static HDD_STATUS: CriticalCell<HddStatus> = CriticalCell::new(HddStatus::NotInitialized);
    static HDD_MOD_MASK: CriticalCell<(u32, u8)> = CriticalCell::new((u32::MAX, 0));
    static CDFS_EPOCH: CriticalCell<u32> = CriticalCell::new(u32::MAX);

    fn load_embedded_or_disk(embedded: Option<&[u8]>, names: &[&str], args: &str) -> bool {
        if let Some(bytes) = embedded {
            if load_module_buffer(bytes, args).is_ok() {
                return true;
            }
        }
        let mut buf = [0u8; 88];
        for prefix in HDD_IRX_PREFIXES {
            let is_cdrom = prefix.starts_with("cdrom0:");
            for &name in names {
                let pb = prefix.as_bytes();
                let nb = name.as_bytes();
                let suffix: &[u8] = if is_cdrom { b";1" } else { b"" };
                let total = pb.len() + nb.len() + suffix.len();
                if total > buf.len() {
                    continue;
                }
                buf[..pb.len()].copy_from_slice(pb);
                for (i, &b) in nb.iter().enumerate() {
                    buf[pb.len() + i] = if is_cdrom { b.to_ascii_uppercase() } else { b };
                }
                buf[pb.len() + nb.len()..total].copy_from_slice(suffix);
                if let Ok(p) = core::str::from_utf8(&buf[..total]) {
                    if load_module_path(p, args).is_ok() {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn ensure_filexio(bundle: &HddIrxBundle<'_>) -> bool {
        if fxio_init().is_ok() {
            return true;
        }
        let iox = load_embedded_or_disk(bundle.iomanx, &["iomanX.irx", "IOMANX.IRX"], "");
        let fxio = load_embedded_or_disk(bundle.filexio, &["fileXio.irx", "FILEXIO.IRX"], "");
        if iox && fxio {
            fxio_init().is_ok()
        } else {
            false
        }
    }

    pub fn ensure_cdfs(bundle: &HddIrxBundle<'_>) -> bool {
        let epoch = iop_reboot_count();
        if CDFS_EPOCH.get() == epoch {
            return true;
        }
        if load_embedded_or_disk(bundle.cdfs, &["cdfs.irx", "CDFS.IRX"], "") {
            CDFS_EPOCH.set(epoch);
            return true;
        }
        false
    }

    fn probe_hdd0() -> bool {
        if let Ok(fd) = fxio_dopen("hdd0:") {
            let _ = fxio_dclose(fd);
            return true;
        }
        false
    }

    pub fn mount_hdd_stack(bundle: &HddIrxBundle<'_>) -> HddStatus {
        let epoch = iop_reboot_count();
        if probe_hdd0() {
            HDD_EPOCH.set(epoch);
            HDD_STATUS.set(HddStatus::Ready);
            return HddStatus::Ready;
        }

        if HDD_EPOCH.get() != epoch {
            if !ensure_filexio(bundle) {
                HDD_STATUS.set(HddStatus::DriversMissing);
                return HddStatus::DriversMissing;
            }
            // Track each loaded module bit per IOP epoch so partial retries never reload `ps2dev9`/`ps2atad`.
            let mut mask = HDD_MOD_MASK.with(|(m_ep, m)| {
                if *m_ep != epoch {
                    *m_ep = epoch;
                    *m = 0;
                }
                *m
            });
            if (mask & 1) == 0
                && load_embedded_or_disk(
                    bundle.ps2dev9,
                    &["ps2dev9.irx", "dev9.irx", "PS2DEV9.IRX"],
                    "",
                )
            {
                mask |= 1;
            }
            if (mask & 1) != 0
                && (mask & 2) == 0
                && load_embedded_or_disk(
                    bundle.ps2atad,
                    &["ps2atad.irx", "atad.irx", "PS2ATAD.IRX"],
                    "",
                )
            {
                mask |= 2;
            }
            // Standard PS2SDK HDD/PFS driver arguments (`-o 4 -n 20` for ps2hdd, `-m 4 -o 10 -n 40` for ps2fs).
            if (mask & 2) != 0
                && (mask & 4) == 0
                && load_embedded_or_disk(
                    bundle.ps2hdd,
                    &["ps2hdd.irx", "ps2hdd-osd.irx", "PS2HDD.IRX"],
                    "-o\04\0-n\020\0",
                )
            {
                mask |= 4;
            }
            if (mask & 4) != 0
                && (mask & 8) == 0
                && load_embedded_or_disk(
                    bundle.ps2fs,
                    &["ps2fs.irx", "ps2fs-osd.irx", "PS2FS.IRX"],
                    "-m\04\0-o\010\0-n\040\0",
                )
            {
                mask |= 8;
            }
            HDD_MOD_MASK.set((epoch, mask));
            if mask != 0x0F {
                HDD_STATUS.set(HddStatus::DriversMissing);
                return HddStatus::DriversMissing;
            }
            HDD_EPOCH.set(epoch);
        }

        for _ in 0..8 {
            for _ in 0..4_096 {
                spin_nops();
            }
            if probe_hdd0() {
                HDD_STATUS.set(HddStatus::Ready);
                return HddStatus::Ready;
            }
        }
        // Distinguish connected-but-unformatted (`HDIOC_STATUS == 1`) from absent HDD (`2` / err).
        if fxio_devctl_ret("hdd0:", HDIOC_STATUS) == Ok(1) {
            HDD_STATUS.set(HddStatus::Unformatted);
            return HddStatus::Unformatted;
        }
        HDD_STATUS.set(HddStatus::DeviceUnavailable);
        HddStatus::DeviceUnavailable
    }

    /// Formats the internal PS2 HDD (`hdd0:`) with the APA partition table via `FILEXIO_FORMAT`,
    /// creating the default `__mbr`, `__net`, `__system`, `__sysconf`, and `__common` partitions.
    pub fn format_hdd_apa(bundle: &HddIrxBundle<'_>) -> Result<(), VfsError> {
        let st = mount_hdd_stack(bundle);
        if matches!(st, HddStatus::DriversMissing | HddStatus::DeviceUnavailable) {
            return Err(VfsError::AssetNotFound);
        }
        let _ = fxio_umount("pfs0:");
        fxio_format("hdd0:", "", &[])?;
        if probe_hdd0() || fxio_devctl_ret("hdd0:", HDIOC_STATUS) == Ok(0) {
            HDD_STATUS.set(HddStatus::Ready);
            Ok(())
        } else {
            Err(VfsError::IoError)
        }
    }

    pub fn mount_pfs0(partition_name: &str) -> Result<(), VfsError> {
        let mut dev = [0u8; 96];
        let p = partition_name.trim_start_matches("hdd0:").trim_matches('/');
        let prefix = b"hdd0:";
        let pb = p.as_bytes();
        if prefix.len() + pb.len() > dev.len() {
            return Err(VfsError::PathTooLong);
        }
        dev[..prefix.len()].copy_from_slice(prefix);
        dev[prefix.len()..prefix.len() + pb.len()].copy_from_slice(pb);
        let blk = core::str::from_utf8(&dev[..prefix.len() + pb.len()]).map_err(|_| VfsError::PathTooLong)?;
        let _ = fxio_umount("pfs0:");
        fxio_mount("pfs0:", blk, FXIO_MOUNT_RDWR)
    }

    pub fn umount_pfs0() -> Result<(), VfsError> {
        fxio_umount("pfs0:")
    }

    #[inline]
    pub fn last_status() -> HddStatus {
        HDD_STATUS.get()
    }
}

#[cfg(not(target_arch = "mips"))]
pub mod hw {
    use crate::vfs::VfsError;

    use super::*;

    #[inline]
    pub fn mount_hdd_stack(_bundle: &HddIrxBundle<'_>) -> HddStatus {
        HddStatus::DriversMissing
    }

    #[inline]
    pub fn format_hdd_apa(_bundle: &HddIrxBundle<'_>) -> Result<(), VfsError> {
        Err(VfsError::AssetNotFound)
    }

    #[inline]
    pub fn ensure_cdfs(_bundle: &HddIrxBundle<'_>) -> bool {
        false
    }

    #[inline]
    pub fn mount_pfs0(_partition_name: &str) -> Result<(), VfsError> {
        Err(VfsError::AssetNotFound)
    }

    #[inline]
    pub fn umount_pfs0() -> Result<(), VfsError> {
        Err(VfsError::AssetNotFound)
    }

    #[inline]
    pub fn last_status() -> HddStatus {
        HddStatus::NotInitialized
    }
}
