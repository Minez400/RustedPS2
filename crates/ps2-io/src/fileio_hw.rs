//! Hardware EE `FILEIO` (`0x8000_0001`) SIFRPC file operations (`open`, `close`, `read`, `write`, `lseek`).

#![cfg(target_arch = "mips")]

use core::ptr::{read_volatile, write_volatile};

use ps2_hal::mmio::{to_dma_phys_addr, to_uncached_addr};

use crate::fileio::{
    copy_path_bytes, FioFdArg, FioFn, FioLseekArg, FioOpenArg, FioReadArg, FioReadData,
    FioWriteArg, OpenFlags, SeekFrom, FIO_PATH_MAX,
};
use crate::sif::SifServerId;
use crate::sif_rpc::hw::{AlignedDmaBuf, SifRpcClient};
use crate::sif_rpc::SifError;
use crate::vfs::VfsError;

const FIO_CHUNK: usize = 16_384;

#[repr(C)]
struct IntrStorage(FioReadData, [u8; 208]);

pub(crate) static FIO_CLIENT: SifRpcClient = SifRpcClient::new();
static FIO_RECV: AlignedDmaBuf<[i32; 16]> = AlignedDmaBuf::new([0; 16]);
static FIO_INTR_DATA: AlignedDmaBuf<IntrStorage> =
    AlignedDmaBuf::new(IntrStorage(FioReadData::zeroed(), [0; 208]));
static FIO_OPEN_ARG: AlignedDmaBuf<FioOpenArg> = AlignedDmaBuf::new(FioOpenArg {
    mode: 0,
    name: [0; FIO_PATH_MAX],
});
static FIO_READ_ARG: AlignedDmaBuf<FioReadArg> = AlignedDmaBuf::new(FioReadArg {
    fd: 0,
    ptr: 0,
    size: 0,
    read_data: 0,
});
static FIO_WRITE_ARG: AlignedDmaBuf<FioWriteArg> = AlignedDmaBuf::new(FioWriteArg {
    fd: 0,
    ptr: 0,
    size: 0,
    mis: 0,
    aligned: [0; 16],
});
static FIO_LSEEK_ARG: AlignedDmaBuf<FioLseekArg> = AlignedDmaBuf::new(FioLseekArg {
    fd_or_result: 0,
    offset: 0,
    whence: 0,
});
static FIO_IO_DMA: AlignedDmaBuf<[u8; FIO_CHUNK]> = AlignedDmaBuf::new([0; FIO_CHUNK]);
pub(crate) static FIO_FD_ARG: AlignedDmaBuf<FioFdArg> =
    AlignedDmaBuf::new(FioFdArg { fd_or_result: 0 });

pub(crate) fn map_sif_err(_: SifError) -> VfsError {
    VfsError::IoError
}

pub fn fio_init() -> Result<(), VfsError> {
    if FIO_CLIENT
        .ensure_bound(SifServerId::FileIo as u32, 16_384)
        .map_err(map_sif_err)?
    {
        Ok(())
    } else {
        Err(VfsError::IoError)
    }
}

pub fn fio_open(path: &str, flags: OpenFlags) -> Result<i32, VfsError> {
    fio_init()?;
    let mut name = [0u8; FIO_PATH_MAX];
    copy_path_bytes(path, &mut name)?;
    let fd = FIO_OPEN_ARG.with_uncached(|arg_uc, send_phys| {
        unsafe {
            write_volatile(
                arg_uc,
                FioOpenArg {
                    mode: flags.bits(),
                    name,
                },
            );
        }
        FIO_RECV.with_uncached(|recv_uc, recv_phys| {
            FIO_CLIENT
                .call_bound_uncached(
                    FioFn::Open as i32,
                    send_phys,
                    core::mem::size_of::<FioOpenArg>(),
                    recv_phys,
                    4,
                )
                .map_err(map_sif_err)?;
            Ok(unsafe { read_volatile(recv_uc.cast::<i32>()) })
        })
    })?;
    if fd < 0 {
        Err(VfsError::AssetNotFound)
    } else {
        Ok(fd)
    }
}

pub fn fio_close(fd: i32) -> Result<(), VfsError> {
    fio_init()?;
    FIO_FD_ARG.with_uncached(|arg_uc, phys| {
        unsafe { write_volatile(&mut (*arg_uc).fd_or_result, fd) };
        FIO_CLIENT
            .call_bound_uncached(
                FioFn::Close as i32,
                phys,
                core::mem::size_of::<FioFdArg>(),
                phys,
                4,
            )
            .map_err(map_sif_err)
    })
}

pub fn fio_read(fd: i32, buf: &mut [u8]) -> Result<usize, VfsError> {
    if buf.is_empty() {
        return Ok(0);
    }
    fio_init()?;
    let chunk = buf.len().min(FIO_CHUNK);
    FIO_INTR_DATA.with_uncached(|intr_storage_uc, intr_phys| {
        let intr_uc = intr_storage_uc.cast::<FioReadData>();
        unsafe { write_volatile(intr_uc, FioReadData::zeroed()) };

        FIO_IO_DMA.with_uncached(|dma_uc_arr, dma_phys| {
            let dma_uc = dma_uc_arr.cast::<u8>();
            let res = FIO_READ_ARG.with_uncached(|arg_uc, send_phys| {
                unsafe {
                    write_volatile(
                        arg_uc,
                        FioReadArg {
                            fd,
                            ptr: dma_phys,
                            size: chunk as i32,
                            read_data: intr_phys,
                        },
                    );
                }
                FIO_RECV.with_uncached(|recv_uc, recv_phys| {
                    FIO_CLIENT
                        .call_bound_uncached(
                            FioFn::Read as i32,
                            send_phys,
                            core::mem::size_of::<FioReadArg>(),
                            recv_phys,
                            4,
                        )
                        .map_err(map_sif_err)?;
                    Ok(unsafe { read_volatile(recv_uc.cast::<i32>()) })
                })
            })?;
            if res < 0 {
                return Err(VfsError::IoError);
            }

            let rd = unsafe { read_volatile(intr_uc) };
            let dma_start = dma_phys as usize;
            let dma_end = dma_start + FIO_CHUNK;
            if rd.size1 > 0 && rd.dest1 != 0 {
                let d = to_dma_phys_addr(rd.dest1 as usize) as usize;
                let n = (rd.size1 as usize).min(rd.buf1.len());
                if d >= dma_start && d.saturating_add(n) <= dma_end {
                    let dst = to_uncached_addr(d) as *mut u8;
                    unsafe { core::ptr::copy_nonoverlapping(rd.buf1.as_ptr(), dst, n) };
                }
            }
            if rd.size2 > 0 && rd.dest2 != 0 {
                let d = to_dma_phys_addr(rd.dest2 as usize) as usize;
                let n = (rd.size2 as usize).min(rd.buf2.len());
                if d >= dma_start && d.saturating_add(n) <= dma_end {
                    let dst = to_uncached_addr(d) as *mut u8;
                    unsafe { core::ptr::copy_nonoverlapping(rd.buf2.as_ptr(), dst, n) };
                }
            }

            let n = (res as usize).min(chunk);
            unsafe { core::ptr::copy_nonoverlapping(dma_uc, buf.as_mut_ptr(), n) };
            Ok(n)
        })
    })
}

pub fn fio_write(fd: i32, data: &[u8]) -> Result<usize, VfsError> {
    if data.is_empty() {
        return Ok(0);
    }
    fio_init()?;
    let chunk = data.len().min(FIO_CHUNK);
    let res = FIO_IO_DMA.with_uncached(|dma_uc_arr, dma_phys| {
        let dma_uc = dma_uc_arr.cast::<u8>();
        unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), dma_uc, chunk) };
        FIO_WRITE_ARG.with_uncached(|arg_uc, send_phys| {
            unsafe {
                write_volatile(
                    arg_uc,
                    FioWriteArg {
                        fd,
                        ptr: dma_phys,
                        size: chunk as u32,
                        mis: 0,
                        aligned: [0; 16],
                    },
                );
            }
            FIO_RECV.with_uncached(|recv_uc, recv_phys| {
                FIO_CLIENT
                    .call_bound_uncached(
                        FioFn::Write as i32,
                        send_phys,
                        core::mem::size_of::<FioWriteArg>(),
                        recv_phys,
                        4,
                    )
                    .map_err(map_sif_err)?;
                Ok(unsafe { read_volatile(recv_uc.cast::<i32>()) })
            })
        })
    })?;
    if res < 0 {
        Err(VfsError::IoError)
    } else {
        Ok((res as usize).min(chunk))
    }
}

pub fn fio_lseek(fd: i32, pos: SeekFrom) -> Result<u64, VfsError> {
    fio_init()?;
    let (whence, offset) = pos.to_whence_and_offset();
    let res = FIO_LSEEK_ARG.with_uncached(|arg_uc, phys| {
        unsafe {
            write_volatile(
                arg_uc,
                FioLseekArg {
                    fd_or_result: fd,
                    offset,
                    whence,
                },
            );
        }
        FIO_CLIENT
            .call_bound_uncached(
                FioFn::Lseek as i32,
                phys,
                core::mem::size_of::<FioLseekArg>(),
                phys,
                4,
            )
            .map_err(map_sif_err)?;
        Ok(unsafe { read_volatile(&(*arg_uc).fd_or_result) })
    })?;
    if res < 0 {
        Err(VfsError::IoError)
    } else {
        Ok(res as u64)
    }
}
