//! Pure-Rust `#![no_std]` `FILEXIO` (`0x0B0B_0B00`) + `IOMANX` (`ps2hdd` / `ps2fs` / `cdfs`) ABI types.
//!
//! Struct layouts and command IDs match `ps2dev/ps2sdk` (`common/include/fileXio.h` and `iox_stat.h`).

pub const FILEXIO_IRX_ID: u32 = 0x0B0B_0B00;
pub const FXIO_PATH_MAX: usize = 512;
pub const FXIO_IOX_NAME_MAX: usize = 256;

/// Mount flags for `fxio_mount` (`FIO_MT_RDWR` / `FIO_MT_RDONLY`).
pub const FXIO_MOUNT_RDWR: i32 = 0;
pub const FXIO_MOUNT_RDONLY: i32 = 1;

/// APA partition type value in `IoxStat::mode` identifying a mountable PFS partition (`APA_TYPE_PFS`).
pub const APA_TYPE_PFS: u32 = 0x0100;
/// `ps2hdd` `devctl("hdd0:", HDIOC_STATUS)` opcode (`hdd-ioctl.h`): returns `0` = APA formatted,
/// `1` = connected but unformatted, `2` = not connected.
pub const HDIOC_STATUS: i32 = 0x4807;
pub const FXIO_FORMAT_DEV_MAX: usize = 128;
pub const FXIO_DEVCTL_BUF_MAX: usize = 2048;

/// RPC function numbers (`enum FILEXIO_CMDS` in `ps2sdk/common/include/fileXio.h`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileXioFn {
    Dopen = 0x01,
    Dread = 0x02,
    Dclose = 0x03,
    Mount = 0x04,
    Umount = 0x05,
    Getdir = 0x06,
    Stop = 0x07,
    Copyfile = 0x08,
    Open = 0x09,
    Close = 0x0A,
    Read = 0x0B,
    Write = 0x0C,
    Lseek = 0x0D,
    Ioctl = 0x0E,
    Rmdir = 0x0F,
    Getstat = 0x10,
    Chstat = 0x11,
    Format = 0x12,
    Adddrv = 0x13,
    Deldrv = 0x14,
    Rename = 0x15,
    Chdir = 0x16,
    Sync = 0x17,
    Devctl = 0x18,
    Symlink = 0x19,
    Readlink = 0x1A,
    Ioctl2 = 0x1B,
    Lseek64 = 0x1C,
    Mkdir = 0x1D,
    Remove = 0x1E,
    GetDeviceList = 0x1F,
    SetRwBuffSize = 0x20,
}

/// `iox_stat_t` in `iox_stat.h` (`64` bytes aligned to `64`).
#[repr(C, align(64))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoxStat {
    pub mode: u32,
    pub attr: u32,
    pub size: u32,
    pub ctime: [u8; 8],
    pub atime: [u8; 8],
    pub mtime: [u8; 8],
    pub hisize: u32,
    pub private_0: u32,
    pub private_1: u32,
    pub private_2: u32,
    pub private_3: u32,
    pub private_4: u32,
    pub private_5: u32,
}

impl IoxStat {
    pub const MODE_TYPE_MASK: u32 = 0xF000;
    pub const MODE_DIR: u32 = 0x1000;
    pub const MODE_REG: u32 = 0x2000;

    pub const fn zeroed() -> Self {
        Self {
            mode: 0,
            attr: 0,
            size: 0,
            ctime: [0; 8],
            atime: [0; 8],
            mtime: [0; 8],
            hisize: 0,
            private_0: 0,
            private_1: 0,
            private_2: 0,
            private_3: 0,
            private_4: 0,
            private_5: 0,
        }
    }

    pub const SO_MODE_MASK: u32 = 0x0038;
    pub const SO_MODE_DIR: u32 = 0x0020;
    pub const SO_MODE_REG: u32 = 0x0010;

    #[inline]
    pub const fn is_dir(&self) -> bool {
        (self.mode & Self::MODE_TYPE_MASK) == Self::MODE_DIR
            || (self.mode & Self::SO_MODE_MASK) == Self::SO_MODE_DIR
    }

    #[inline]
    pub const fn is_pfs_partition(&self) -> bool {
        self.mode == APA_TYPE_PFS
    }

    #[inline]
    pub const fn full_size(&self) -> u64 {
        (self.size as u64) | ((self.hisize as u64) << 32)
    }
}

/// `iox_dirent_t` in `iox_stat.h` (`384` bytes aligned to `64`).
#[repr(C, align(64))]
#[derive(Clone, Copy, Debug)]
pub struct IoxDirent {
    pub stat: IoxStat,
    pub name: [u8; FXIO_IOX_NAME_MAX],
    pub privdata: u32,
}

impl IoxDirent {
    pub const fn zeroed() -> Self {
        Self {
            stat: IoxStat::zeroed(),
            name: [0; FXIO_IOX_NAME_MAX],
            privdata: 0,
        }
    }

    pub fn name_str(&self) -> &str {
        let len = self
            .name
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.name.len());
        core::str::from_utf8(&self.name[..len]).unwrap_or("")
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FxioMountPkt {
    pub blockdevice: [u8; FXIO_PATH_MAX],
    pub mountpoint: [u8; FXIO_PATH_MAX],
    pub flags: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FxioPathPkt {
    pub pathname: [u8; FXIO_PATH_MAX],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FxioRenamePkt {
    pub source: [u8; FXIO_PATH_MAX],
    pub dest: [u8; FXIO_PATH_MAX],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FxioOpenPkt {
    pub pathname: [u8; FXIO_PATH_MAX],
    pub flags: i32,
    pub mode: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FxioMkdirPkt {
    pub pathname: [u8; FXIO_PATH_MAX],
    pub mode: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FxioFdPkt {
    pub fd: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FxioDreadPkt {
    pub fd: i32,
    pub dirent: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FxioReadPkt {
    pub fd: i32,
    pub buffer: u32,
    pub size: i32,
    pub intr_data: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FxioWritePkt {
    pub fd: i32,
    pub buffer: u32,
    pub size: i32,
    pub unaligned_len: u32,
    pub unaligned_data: [u8; 64],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FxioLseekPkt {
    pub fd: i32,
    pub offset: u32,
    pub whence: i32,
}

/// `rests_pkt` (`144` bytes in `fileXio.h`) used by `fileXioRead` alignment fixups.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FxioRestsPkt {
    pub ssize: i32,
    pub esize: i32,
    pub sbuf: u32,
    pub ebuf: u32,
    pub sbuffer: [u8; 64],
    pub ebuffer: [u8; 64],
}

impl FxioRestsPkt {
    pub const fn zeroed() -> Self {
        Self {
            ssize: 0,
            esize: 0,
            sbuf: 0,
            ebuf: 0,
            sbuffer: [0; 64],
            ebuffer: [0; 64],
        }
    }
}

/// `fxio_format_packet` (`1156` bytes in `fileXio.h`, verified against `fileXio.irx`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FxioFormatPkt {
    pub dev: [u8; FXIO_FORMAT_DEV_MAX],
    pub blockdev: [u8; FXIO_PATH_MAX],
    pub arg: [u8; FXIO_PATH_MAX],
    pub arglen: i32,
}

/// `fxio_devctl_packet` (`4116` bytes in `fileXio.h`, verified against `fileXio.irx`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FxioDevctlPkt {
    pub name: [u8; FXIO_DEVCTL_BUF_MAX],
    pub arg: [u8; FXIO_DEVCTL_BUF_MAX],
    pub cmd: i32,
    pub arglen: u32,
    pub outbuf: u32,
    pub outlen: u32,
    pub intr_data: u32,
}

pub fn copy_fxio_path(src: &str, dst: &mut [u8; FXIO_PATH_MAX]) -> bool {
    copy_fxio_cstr(src, dst)
}

pub fn copy_fxio_cstr(src: &str, dst: &mut [u8]) -> bool {
    let bytes = src.as_bytes();
    if bytes.len() >= dst.len() {
        return false;
    }
    dst.fill(0);
    dst[..bytes.len()].copy_from_slice(bytes);
    true
}
