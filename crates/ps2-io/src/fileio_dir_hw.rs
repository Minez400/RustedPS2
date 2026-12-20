//! Hardware EE `FILEIO` directory/stat/path RPCs and RAII `FileHandle`.

#![cfg(target_arch = "mips")]

use core::ptr::{read_volatile, write_volatile};

use crate::fileio::{
    copy_path_bytes, FioDreadArg, FioFn, FioGetstatArg, FioPathArg, IoDirent, IoStat, OpenFlags,
    SeekFrom, VfsReadSeek, FIO_PATH_MAX,
};
use crate::fileio_hw::{
    fio_close, fio_init, fio_lseek, fio_open, fio_read, fio_write, map_sif_err, FIO_CLIENT,
    FIO_FD_ARG,
};
use crate::sif_rpc::hw::AlignedDmaBuf;
use crate::vfs::VfsError;

static FIO_DREAD_ARG: AlignedDmaBuf<FioDreadArg> = AlignedDmaBuf::new(FioDreadArg {
    fd_or_result: 0,
    buf: 0,
});
static FIO_GETSTAT_ARG: AlignedDmaBuf<FioGetstatArg> = AlignedDmaBuf::new(FioGetstatArg {
    buf_or_result: 0,
    name: [0; FIO_PATH_MAX],
});
static FIO_PATH_ARG: AlignedDmaBuf<FioPathArg> = AlignedDmaBuf::new(FioPathArg {
    path: [0; FIO_PATH_MAX],
});
static FIO_DIRENT_DMA: AlignedDmaBuf<IoDirent> = AlignedDmaBuf::new(IoDirent::zeroed());
static FIO_STAT_DMA: AlignedDmaBuf<IoStat> = AlignedDmaBuf::new(IoStat {
    mode: 0,
    attr: 0,
    size: 0,
    ctime: [0; 8],
    atime: [0; 8],
    mtime: [0; 8],
    hisize: 0,
});

pub fn fio_dopen(path: &str) -> Result<i32, VfsError> {
    fio_init()?;
    let mut raw = [0u8; FIO_PATH_MAX];
    copy_path_bytes(path, &mut raw)?;
    let dfd = FIO_PATH_ARG.with_uncached(|arg_uc, phys| {
        unsafe { write_volatile(&mut (*arg_uc).path, raw) };
        FIO_CLIENT
            .call_bound_uncached(
                FioFn::Dopen as i32,
                phys,
                core::mem::size_of::<FioPathArg>(),
                phys,
                4,
            )
            .map_err(map_sif_err)?;
        Ok(unsafe { read_volatile(arg_uc.cast::<i32>()) })
    })?;
    if dfd < 0 {
        Err(VfsError::AssetNotFound)
    } else {
        Ok(dfd)
    }
}

pub fn fio_dclose(dfd: i32) -> Result<(), VfsError> {
    fio_init()?;
    FIO_FD_ARG.with_uncached(|arg_uc, phys| {
        unsafe { write_volatile(&mut (*arg_uc).fd_or_result, dfd) };
        FIO_CLIENT
            .call_bound_uncached(
                FioFn::Dclose as i32,
                phys,
                core::mem::size_of::<crate::fileio::FioFdArg>(),
                phys,
                4,
            )
            .map_err(map_sif_err)
    })
}

pub fn fio_dread(dfd: i32, out: &mut IoDirent) -> Result<bool, VfsError> {
    fio_init()?;
    FIO_DIRENT_DMA.with_uncached(|dma_uc, dma_phys| {
        unsafe { write_volatile(dma_uc, IoDirent::zeroed()) };
        let res = FIO_DREAD_ARG.with_uncached(|arg_uc, phys| {
            unsafe {
                write_volatile(
                    arg_uc,
                    FioDreadArg {
                        fd_or_result: dfd,
                        buf: dma_phys,
                    },
                );
            }
            FIO_CLIENT
                .call_bound_uncached(
                    FioFn::Dread as i32,
                    phys,
                    core::mem::size_of::<FioDreadArg>(),
                    phys,
                    4,
                )
                .map_err(map_sif_err)?;
            Ok(unsafe { read_volatile(&(*arg_uc).fd_or_result) })
        })?;
        if res > 0 {
            *out = unsafe { read_volatile(dma_uc) };
            Ok(true)
        } else {
            *out = IoDirent::zeroed();
            Ok(false)
        }
    })
}

pub fn fio_getstat(path: &str) -> Result<IoStat, VfsError> {
    fio_init()?;
    let mut name = [0u8; FIO_PATH_MAX];
    copy_path_bytes(path, &mut name)?;
    FIO_STAT_DMA.with_uncached(|dma_uc, dma_phys| {
        unsafe { write_volatile(dma_uc, IoStat::default()) };
        let res = FIO_GETSTAT_ARG.with_uncached(|arg_uc, phys| {
            unsafe {
                write_volatile(
                    arg_uc,
                    FioGetstatArg {
                        buf_or_result: dma_phys,
                        name,
                    },
                );
            }
            FIO_CLIENT
                .call_bound_uncached(
                    FioFn::Getstat as i32,
                    phys,
                    core::mem::size_of::<FioGetstatArg>(),
                    phys,
                    4,
                )
                .map_err(map_sif_err)?;
            Ok(unsafe { read_volatile(&(*arg_uc).buf_or_result) as i32 })
        })?;
        if res < 0 {
            Err(VfsError::AssetNotFound)
        } else {
            Ok(unsafe { read_volatile(dma_uc) })
        }
    })
}

pub fn fio_path_op(op: FioFn, path: &str) -> Result<(), VfsError> {
    fio_init()?;
    let mut raw = [0u8; FIO_PATH_MAX];
    copy_path_bytes(path, &mut raw)?;
    let res = FIO_PATH_ARG.with_uncached(|arg_uc, phys| {
        unsafe { write_volatile(&mut (*arg_uc).path, raw) };
        FIO_CLIENT
            .call_bound_uncached(
                op as i32,
                phys,
                core::mem::size_of::<FioPathArg>(),
                phys,
                4,
            )
            .map_err(map_sif_err)?;
        Ok(unsafe { read_volatile(arg_uc.cast::<i32>()) })
    })?;
    if res < 0 {
        Err(VfsError::IoError)
    } else {
        Ok(())
    }
}

/// RAII PlayStation 2 IOP `FILEIO` file handle (`host:`, `cdrom0:`, `mass:`, `mc0:`, ...).
pub struct FileHandle {
    fd: i32,
}

impl FileHandle {
    pub fn open(path: &str, flags: OpenFlags) -> Result<Self, VfsError> {
        Ok(Self {
            fd: fio_open(path, flags)?,
        })
    }

    pub fn size(&mut self) -> Result<u64, VfsError> {
        let cur = fio_lseek(self.fd, SeekFrom::Current(0))?;
        let end = fio_lseek(self.fd, SeekFrom::End(0))?;
        let _ = fio_lseek(self.fd, SeekFrom::Set(cur as i32));
        Ok(end)
    }

    pub fn write(&mut self, data: &[u8]) -> Result<usize, VfsError> {
        fio_write(self.fd, data)
    }
}

impl VfsReadSeek for FileHandle {
    fn seek(&mut self, pos: SeekFrom) -> Result<u64, VfsError> {
        fio_lseek(self.fd, pos)
    }

    fn read(&mut self, dst: &mut [u8]) -> Result<usize, VfsError> {
        fio_read(self.fd, dst)
    }
}

impl Drop for FileHandle {
    fn drop(&mut self) {
        if self.fd >= 0 {
            let _ = fio_close(self.fd);
        }
    }
}
