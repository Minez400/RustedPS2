//! USB Mass Storage (`mass:/`) IOP driver initialization (`usbd` + `usbhdfsd` or `bdm` stack).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsbMassStatus {
    /// USB stack has not been probed yet.
    NotInitialized,
    /// Neither embedded nor external (`host:`, `mc0:`, `cdrom0:`) USB IRX drivers were found.
    DriversMissing,
    /// Drivers loaded cleanly on the IOP and `mass:/` responded to `fio_dopen`.
    Mounted,
    /// Drivers loaded, but no FAT32/exFAT pendrive responded yet.
    DeviceUnavailable,
}

/// Optional embedded IOP IRX binaries passed by the application (`include_bytes!`).
#[derive(Clone, Copy, Debug, Default)]
pub struct UsbIrxBundle<'a> {
    pub usbd: Option<&'a [u8]>,
    pub usbhdfsd: Option<&'a [u8]>,
    pub bdm: Option<&'a [u8]>,
    pub bdmfs_fatfs: Option<&'a [u8]>,
    pub usbmass_bd: Option<&'a [u8]>,
}

impl<'a> UsbIrxBundle<'a> {
    pub const EMPTY: Self = Self {
        usbd: None,
        usbhdfsd: None,
        bdm: None,
        bdmfs_fatfs: None,
        usbmass_bd: None,
    };

    #[inline]
    pub const fn has_embedded_legacy(&self) -> bool {
        self.usbd.is_some() && self.usbhdfsd.is_some()
    }

    #[inline]
    pub const fn has_embedded_bdm(&self) -> bool {
        self.usbd.is_some()
            && self.bdm.is_some()
            && self.bdmfs_fatfs.is_some()
            && self.usbmass_bd.is_some()
    }
}

/// Runtime `(usbd, usbhdfsd)` search order across host, Memory Card homebrew folders, and disc.
pub const USB_LEGACY_CANDIDATES: [(&str, &str); 6] = [
    ("host:usbd.irx", "host:usbhdfsd.irx"),
    ("host:irx/usbd.irx", "host:irx/usbhdfsd.irx"),
    ("mc0:/SYS-CONF/USBD.IRX", "mc0:/SYS-CONF/USBHDFSD.IRX"),
    ("mc0:/BOOT/USBD.IRX", "mc0:/BOOT/USBHDFSD.IRX"),
    ("mc1:/BOOT/USBD.IRX", "mc1:/BOOT/USBHDFSD.IRX"),
    ("cdrom0:\\IRX\\USBD.IRX;1", "cdrom0:\\IRX\\USBHDFSD.IRX;1"),
];

/// Modern PS2SDK BDM (`usbd` + `bdm` + `bdmfs_fatfs` + `usbmass_bd`) search prefixes.
pub const USB_BDM_PREFIXES: [&str; 4] = [
    "host:",
    "host:irx/",
    "mc0:/SYS-CONF/",
    "mc0:/BOOT/",
];

#[cfg(target_arch = "mips")]
pub mod hw {
    use ps2_hal::critical::CriticalCell;
    use ps2_hal::syscall::spin_nops;

    use crate::fileio::hw::{fio_dclose, fio_dopen};
    use crate::iop::hw::{load_module_buffer, load_module_path};
    use crate::sif_rpc::hw::iop_reboot_count;

    use super::*;

    static USB_LOADED_EPOCH: CriticalCell<u32> = CriticalCell::new(u32::MAX);
    static USB_LAST_STATUS: CriticalCell<UsbMassStatus> =
        CriticalCell::new(UsbMassStatus::NotInitialized);

    fn probe_mass_root() -> bool {
        if let Ok(dfd) = fio_dopen("mass:/") {
            let _ = fio_dclose(dfd);
            return true;
        }
        false
    }

    fn load_embedded_usb_stack(bundle: &UsbIrxBundle<'_>) -> bool {
        // Prefer modern PS2SDK BDM stack (FAT32 + exFAT) when all 4 modules are bundled.
        if let (Some(usbd), Some(bdm), Some(fatfs), Some(mass_bd)) = (
            bundle.usbd,
            bundle.bdm,
            bundle.bdmfs_fatfs,
            bundle.usbmass_bd,
        ) {
            if load_module_buffer(usbd, "").is_ok()
                && load_module_buffer(bdm, "").is_ok()
                && load_module_buffer(fatfs, "").is_ok()
                && load_module_buffer(mass_bd, "").is_ok()
            {
                return true;
            }
        }
        if let (Some(usbd), Some(usbhdfsd)) = (bundle.usbd, bundle.usbhdfsd) {
            if load_module_buffer(usbd, "").is_ok() && load_module_buffer(usbhdfsd, "").is_ok() {
                return true;
            }
        }
        false
    }

    fn load_external_usb_stack() -> bool {
        let mut usbd_loaded = false;
        for &(usbd, usbhdfsd) in &USB_LEGACY_CANDIDATES {
            if !usbd_loaded && load_module_path(usbd, "").is_ok() {
                usbd_loaded = true;
            }
            if usbd_loaded && load_module_path(usbhdfsd, "").is_ok() {
                return true;
            }
        }

        let mut buf = [0u8; 64];
        let mut bdm_loaded = false;
        let mut fat_loaded = false;
        for prefix in USB_BDM_PREFIXES {
            if !usbd_loaded {
                let Some(usbd) = join_name(prefix, "usbd.irx", &mut buf) else {
                    continue;
                };
                if load_module_path(usbd, "").is_ok() {
                    usbd_loaded = true;
                } else {
                    continue;
                }
            }
            if !bdm_loaded {
                bdm_loaded = join_name(prefix, "bdm.irx", &mut buf)
                    .map(|p| load_module_path(p, "").is_ok())
                    .unwrap_or(false);
            }
            if bdm_loaded && !fat_loaded {
                fat_loaded = join_name(prefix, "bdmfs_fatfs.irx", &mut buf)
                    .map(|p| load_module_path(p, "").is_ok())
                    .unwrap_or(false);
            }
            let mass_ok = if bdm_loaded && fat_loaded {
                join_name(prefix, "usbmass_bd.irx", &mut buf)
                    .map(|p| load_module_path(p, "").is_ok())
                    .unwrap_or(false)
            } else {
                false
            };
            if bdm_loaded && fat_loaded && mass_ok {
                return true;
            }
        }
        false
    }

    fn join_name<'a>(prefix: &str, leaf: &str, buf: &'a mut [u8; 64]) -> Option<&'a str> {
        let pb = prefix.as_bytes();
        let lb = leaf.as_bytes();
        if pb.len() + lb.len() > buf.len() {
            return None;
        }
        buf[..pb.len()].copy_from_slice(pb);
        buf[pb.len()..pb.len() + lb.len()].copy_from_slice(lb);
        core::str::from_utf8(&buf[..pb.len() + lb.len()]).ok()
    }

    /// Ensures USB Mass Storage IOP modules are loaded (if available) and waits briefly for enumeration.
    pub fn mount_mass_storage(bundle: &UsbIrxBundle<'_>) -> UsbMassStatus {
        let epoch = iop_reboot_count();
        if probe_mass_root() {
            USB_LOADED_EPOCH.set(epoch);
            USB_LAST_STATUS.set(UsbMassStatus::Mounted);
            return UsbMassStatus::Mounted;
        }

        if USB_LOADED_EPOCH.get() != epoch {
            let loaded = load_embedded_usb_stack(bundle) || load_external_usb_stack();
            if !loaded {
                USB_LAST_STATUS.set(UsbMassStatus::DriversMissing);
                return UsbMassStatus::DriversMissing;
            }
            USB_LOADED_EPOCH.set(epoch);
        }

        // IOP USB bus reset + FAT superblock mount takes a few hundred milliseconds after IRX init.
        for _ in 0..24 {
            for _ in 0..8_192 {
                spin_nops();
            }
            if probe_mass_root() {
                USB_LAST_STATUS.set(UsbMassStatus::Mounted);
                return UsbMassStatus::Mounted;
            }
        }

        USB_LAST_STATUS.set(UsbMassStatus::DeviceUnavailable);
        UsbMassStatus::DeviceUnavailable
    }

    #[inline]
    pub fn last_status() -> UsbMassStatus {
        USB_LAST_STATUS.get()
    }
}

#[cfg(not(target_arch = "mips"))]
pub mod hw {
    use super::*;

    #[inline]
    pub fn mount_mass_storage(_bundle: &UsbIrxBundle<'_>) -> UsbMassStatus {
        UsbMassStatus::DriversMissing
    }

    #[inline]
    pub fn last_status() -> UsbMassStatus {
        UsbMassStatus::NotInitialized
    }
}
