//! Real EE `FILEIO` (`0x8000_0001`) SIFRPC client + host-testable VFS reader abstraction.
//!
//! All `#[repr(C)]` packet structs strictly match `ps2sdk/common/include/fileio-common.h` and
//! `common/include/io_common.h` for 32-bit PS2 EE SIFRPC transfers.

use crate::vfs::VfsError;

#[cfg(target_arch = "mips")]
pub mod hw {
    pub use crate::fileio_dir_hw::{
        fio_dclose, fio_dopen, fio_dread, fio_getstat, fio_path_op, FileHandle,
    };
    pub use crate::fileio_hw::*;
}

pub const FIO_PATH_MAX: usize = 256;

/// RPC function numbers for IOP `FILEIO` (`0x8000_0001`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FioFn {
    Open = 0,
    Close = 1,
    Read = 2,
    Write = 3,
    Lseek = 4,
    Ioctl = 5,
    Remove = 6,
    Mkdir = 7,
    Rmdir = 8,
    Dopen = 9,
    Dclose = 10,
    Dread = 11,
    Getstat = 12,
    Chstat = 13,
    Format = 14,
    Adddrv = 15,
    Deldrv = 16,
}

/// File open mode flags matching `FIO_O_*` in `ps2sdk/common/include/io_common.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenFlags(pub i32);

impl OpenFlags {
    pub const RDONLY: Self = Self(0x0001);
    pub const WRONLY: Self = Self(0x0002);
    pub const RDWR: Self = Self(0x0003);
    pub const NBLOCK: Self = Self(0x0010);
    pub const APPEND: Self = Self(0x0100);
    pub const CREAT: Self = Self(0x0200);
    pub const TRUNC: Self = Self(0x0400);
    pub const EXCL: Self = Self(0x0800);

    #[inline]
    pub const fn bits(self) -> i32 {
        self.0
    }

    #[inline]
    pub const fn or(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Seek origin matching `FIO_SEEK_SET` (`0`), `CUR` (`1`), `END` (`2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeekFrom {
    Set(i32),
    Current(i32),
    End(i32),
}

impl SeekFrom {
    #[inline]
    pub const fn to_whence_and_offset(self) -> (i32, i32) {
        match self {
            Self::Set(o) => (0, o),
            Self::Current(o) => (1, o),
            Self::End(o) => (2, o),
        }
    }
}

/// `io_stat_t` in `io_common.h` (40 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct IoStat {
    pub mode: u32,
    pub attr: u32,
    pub size: u32,
    pub ctime: [u8; 8],
    pub atime: [u8; 8],
    pub mtime: [u8; 8],
    pub hisize: u32,
}

impl IoStat {
    pub const MODE_DIR: u32 = 0x1000;
    pub const MODE_REG: u32 = 0x2000;
    pub const SO_MODE_MASK: u32 = 0x0038;
    pub const SO_MODE_DIR: u32 = 0x0020;
    pub const SO_MODE_REG: u32 = 0x0010;

    #[inline]
    pub const fn is_dir(&self) -> bool {
        (self.mode & 0xF000) == Self::MODE_DIR
            || (self.mode & Self::SO_MODE_MASK) == Self::SO_MODE_DIR
    }
}

/// `io_dirent_t` in `io_common.h` (300 bytes on EE ILP32 ABI).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct IoDirent {
    pub stat: IoStat,
    pub name: [u8; FIO_PATH_MAX],
    pub privdata: u32,
}

impl IoDirent {
    pub const fn zeroed() -> Self {
        Self {
            stat: IoStat {
                mode: 0,
                attr: 0,
                size: 0,
                ctime: [0; 8],
                atime: [0; 8],
                mtime: [0; 8],
                hisize: 0,
            },
            name: [0; FIO_PATH_MAX],
            privdata: 0,
        }
    }

    pub fn name_str(&self) -> &str {
        let len = self.name.iter().position(|&b| b == 0).unwrap_or(self.name.len());
        core::str::from_utf8(&self.name[..len]).unwrap_or("")
    }
}

/// `struct _fio_read_data` (`48` bytes): unaligned boundary fragments written by IOP `FILEIO`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FioReadData {
    pub size1: u32,
    pub size2: u32,
    pub dest1: u32,
    pub dest2: u32,
    pub buf1: [u8; 16],
    pub buf2: [u8; 16],
}

impl FioReadData {
    pub const fn zeroed() -> Self {
        Self {
            size1: 0,
            size2: 0,
            dest1: 0,
            dest2: 0,
            buf1: [0; 16],
            buf2: [0; 16],
        }
    }
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug)]
pub struct FioOpenArg {
    pub mode: i32,
    pub name: [u8; FIO_PATH_MAX],
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug)]
pub struct FioReadArg {
    pub fd: i32,
    pub ptr: u32,
    pub size: i32,
    pub read_data: u32,
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug)]
pub struct FioWriteArg {
    pub fd: i32,
    pub ptr: u32,
    pub size: u32,
    pub mis: u32,
    pub aligned: [u8; 16],
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug)]
pub struct FioLseekArg {
    pub fd_or_result: i32,
    pub offset: i32,
    pub whence: i32,
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug)]
pub struct FioDreadArg {
    pub fd_or_result: i32,
    pub buf: u32,
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug)]
pub struct FioGetstatArg {
    pub buf_or_result: u32,
    pub name: [u8; FIO_PATH_MAX],
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug)]
pub struct FioPathArg {
    pub path: [u8; FIO_PATH_MAX],
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug)]
pub struct FioFdArg {
    pub fd_or_result: i32,
}

/// Abstract seekable binary reader usable across `.rpak`, `AsyncLoader`, `FileHandle`, and tests.
pub trait VfsReadSeek {
    fn seek(&mut self, pos: SeekFrom) -> Result<u64, VfsError>;
    fn read(&mut self, dst: &mut [u8]) -> Result<usize, VfsError>;

    fn read_exact(&mut self, mut dst: &mut [u8]) -> Result<(), VfsError> {
        while !dst.is_empty() {
            let n = self.read(dst)?;
            if n == 0 {
                return Err(VfsError::CorruptOffsets);
            }
            dst = &mut dst[n..];
        }
        Ok(())
    }

    fn read_at(&mut self, offset: u64, dst: &mut [u8]) -> Result<usize, VfsError> {
        self.seek(SeekFrom::Set(
            i32::try_from(offset).map_err(|_| VfsError::CorruptOffsets)?,
        ))?;
        self.read(dst)
    }
}

/// Zero-allocation in-memory seekable reader over a slice (`&[u8]`).
pub struct SliceReader<'a> {
    data: &'a [u8],
    cursor: usize,
}

impl<'a> SliceReader<'a> {
    #[inline]
    pub const fn new(data: &'a [u8]) -> Self {
        Self { data, cursor: 0 }
    }

    #[inline]
    pub fn read_at(&mut self, offset: usize, dst: &mut [u8]) -> Result<usize, VfsError> {
        if offset >= self.data.len() {
            return Ok(0);
        }
        let avail = &self.data[offset..];
        let n = avail.len().min(dst.len());
        dst[..n].copy_from_slice(&avail[..n]);
        self.cursor = offset + n;
        Ok(n)
    }
}

impl VfsReadSeek for SliceReader<'_> {
    fn seek(&mut self, pos: SeekFrom) -> Result<u64, VfsError> {
        let len = self.data.len() as i64;
        let next = match pos {
            SeekFrom::Set(o) => i64::from(o),
            SeekFrom::Current(o) => self.cursor as i64 + i64::from(o),
            SeekFrom::End(o) => len + i64::from(o),
        };
        if next < 0 {
            return Err(VfsError::CorruptOffsets);
        }
        self.cursor = next.min(len) as usize;
        Ok(self.cursor as u64)
    }

    fn read(&mut self, dst: &mut [u8]) -> Result<usize, VfsError> {
        if self.cursor >= self.data.len() {
            return Ok(0);
        }
        let avail = &self.data[self.cursor..];
        let n = avail.len().min(dst.len());
        dst[..n].copy_from_slice(&avail[..n]);
        self.cursor += n;
        Ok(n)
    }
}

pub fn copy_path_bytes<const N: usize>(path: &str, out: &mut [u8; N]) -> Result<(), VfsError> {
    let bytes = path.as_bytes();
    if bytes.is_empty() || bytes.len() >= N {
        return Err(VfsError::PathTooLong);
    }
    out.fill(0);
    out[..bytes.len()].copy_from_slice(bytes);
    Ok(())
}
