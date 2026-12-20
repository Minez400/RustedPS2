//! PlayStation 2 Virtual Filesystem, real `FILEIO` handles (`host:`, `cdrom0:`, `mass:`, `mc0:`),
//! sector-streaming `.rpak` index, and cooperative `AsyncLoader`.

pub use ps2_engine::async_loader::{AsyncLoadError, AsyncLoader, AsyncTaskId, LoadStatus};
pub use ps2_io::fileio::{IoDirent, IoStat, OpenFlags, SeekFrom, SliceReader, VfsReadSeek};
pub use ps2_io::filexio::{
    FileXioFn, IoxDirent, IoxStat, APA_TYPE_PFS, FXIO_MOUNT_RDONLY, FXIO_MOUNT_RDWR,
};
pub use ps2_io::hdd::{HddIrxBundle, HddStatus};
pub use ps2_io::rpak_stream::RpakStreamIndex;
pub use ps2_io::usb_mass::{UsbIrxBundle, UsbMassStatus};
pub use ps2_io::vfs::{format_ps2_path, MountPoint, RpakSliceReader, VfsError};

#[cfg(target_arch = "mips")]
pub use ps2_io::fileio::hw::{
    fio_close, fio_dclose, fio_dopen, fio_dread, fio_getstat, fio_init, fio_lseek, fio_open,
    fio_path_op, fio_read, fio_write, FileHandle,
};
#[cfg(target_arch = "mips")]
pub use ps2_io::filexio_hw::{
    fxio_dclose, fxio_dopen, fxio_dread, fxio_init, fxio_is_bound, fxio_mkdir, fxio_mount,
    fxio_open, fxio_path_op, fxio_read, fxio_rename, fxio_umount, fxio_write, FxioFileHandle,
};

/// Ergonomic namespace for PS2 filesystem & asset-streaming operations.
pub struct Fs;

impl Fs {
    #[inline]
    pub fn format_path<'a>(
        mount: MountPoint,
        relative_path: &str,
        out_buf: &'a mut [u8],
    ) -> Result<&'a str, VfsError> {
        format_ps2_path(mount, relative_path, out_buf)
    }

    #[cfg(target_arch = "mips")]
    #[inline]
    pub fn open(path: &str, flags: OpenFlags) -> Result<FileHandle, VfsError> {
        FileHandle::open(path, flags)
    }

    #[cfg(target_arch = "mips")]
    #[inline]
    pub fn stat(path: &str) -> Result<IoStat, VfsError> {
        fio_getstat(path)
    }

    #[cfg(target_arch = "mips")]
    #[inline]
    pub fn mkdir(path: &str) -> Result<(), VfsError> {
        fio_path_op(ps2_io::fileio::FioFn::Mkdir, path)
    }

    #[cfg(target_arch = "mips")]
    #[inline]
    pub fn remove(path: &str) -> Result<(), VfsError> {
        fio_path_op(ps2_io::fileio::FioFn::Remove, path)
    }

    #[cfg(target_arch = "mips")]
    #[inline]
    pub fn rmdir(path: &str) -> Result<(), VfsError> {
        fio_path_op(ps2_io::fileio::FioFn::Rmdir, path)
    }

    /// Loads USB mass storage IRX drivers (`usbd` + `usbhdfsd` / `bdm`) and probes `mass:/`.
    #[inline]
    pub fn mount_mass() -> UsbMassStatus {
        ps2_io::usb_mass::hw::mount_mass_storage(&UsbIrxBundle::EMPTY)
    }

    /// Loads USB mass storage drivers using optional embedded IRX blobs first, falling back to runtime paths.
    #[inline]
    pub fn mount_mass_with(bundle: &UsbIrxBundle<'_>) -> UsbMassStatus {
        ps2_io::usb_mass::hw::mount_mass_storage(bundle)
    }

    #[inline]
    pub fn mass_status() -> UsbMassStatus {
        ps2_io::usb_mass::hw::last_status()
    }

    /// Loads `iomanX`/`fileXio` + `ps2dev9`/`ps2atad`/`ps2hdd`/`ps2fs` and probes `hdd0:`.
    #[inline]
    pub fn mount_hdd() -> HddStatus {
        ps2_io::hdd::hw::mount_hdd_stack(&HddIrxBundle::EMPTY)
    }

    /// Loads HDD + FILEXIO stack from optional embedded IRX blobs, falling back to runtime paths.
    #[inline]
    pub fn mount_hdd_with(bundle: &HddIrxBundle<'_>) -> HddStatus {
        ps2_io::hdd::hw::mount_hdd_stack(bundle)
    }

    /// Formats the internal PS2 HDD (`hdd0:`) to APA using optional embedded IRX blobs.
    #[inline]
    pub fn format_hdd_apa_with(bundle: &HddIrxBundle<'_>) -> Result<(), VfsError> {
        ps2_io::hdd::hw::format_hdd_apa(bundle)
    }

    #[inline]
    pub fn mount_cdfs_with(bundle: &HddIrxBundle<'_>) -> bool {
        ps2_io::hdd::hw::ensure_cdfs(bundle)
    }

    #[inline]
    pub fn mount_pfs0(partition: &str) -> Result<(), VfsError> {
        ps2_io::hdd::hw::mount_pfs0(partition)
    }

    #[inline]
    pub fn umount_pfs0() -> Result<(), VfsError> {
        ps2_io::hdd::hw::umount_pfs0()
    }

    #[inline]
    pub fn hdd_status() -> HddStatus {
        ps2_io::hdd::hw::last_status()
    }
}
