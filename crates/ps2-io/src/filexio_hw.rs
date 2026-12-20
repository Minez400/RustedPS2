//! Hardware EE `FILEXIO` (`0x0B0B_0B00`) SIFRPC client for `hdd0:`, `pfs0:`, `cdfs:`, `mass:`, `host:`.

#![cfg(target_arch = "mips")]

use core::ptr::{read_volatile, write_volatile};

use ps2_hal::mmio::{to_dma_phys_addr, to_uncached_addr};

use crate::fileio::{OpenFlags, SeekFrom};
use crate::filexio::{
    copy_fxio_path, FileXioFn, FxioDevctlPkt, FxioDreadPkt, FxioFdPkt, FxioFormatPkt,
    FxioLseekPkt, FxioMkdirPkt, FxioMountPkt, FxioOpenPkt, FxioPathPkt, FxioReadPkt,
    FxioRenamePkt, FxioRestsPkt, FxioWritePkt, IoxDirent, FILEXIO_IRX_ID, FXIO_DEVCTL_BUF_MAX,
    FXIO_FORMAT_DEV_MAX, FXIO_PATH_MAX,
};
use crate::sif_rpc::hw::{AlignedDmaBuf, SifRpcClient};
use crate::vfs::VfsError;

const FXIO_SEND_CAP: usize = 4160;
const FXIO_CHUNK: usize = 16_384;

static FXIO_CLIENT: SifRpcClient = SifRpcClient::new();
static FXIO_SEND: AlignedDmaBuf<[u8; FXIO_SEND_CAP]> = AlignedDmaBuf::new([0; FXIO_SEND_CAP]);
static FXIO_RECV: AlignedDmaBuf<[i32; 16]> = AlignedDmaBuf::new([0; 16]);
static FXIO_DIRENT: AlignedDmaBuf<IoxDirent> = AlignedDmaBuf::new(IoxDirent::zeroed());
static FXIO_RESTS: AlignedDmaBuf<FxioRestsPkt> = AlignedDmaBuf::new(FxioRestsPkt::zeroed());
static FXIO_IO_BUF: AlignedDmaBuf<[u8; FXIO_CHUNK]> = AlignedDmaBuf::new([0; FXIO_CHUNK]);

/// Initializes and binds the EE SIFRPC client to IOP `fileXio.irx` (`0x0B0B_0B00`).
pub fn fxio_init() -> Result<(), VfsError> {
    if FXIO_CLIENT
        .ensure_bound(FILEXIO_IRX_ID, 512)
        .map_err(|_| VfsError::IoError)?
    {
        Ok(())
    } else {
        Err(VfsError::IoError)
    }
}

pub fn fxio_is_bound() -> bool {
    FXIO_CLIENT.is_bound()
}

fn call_fxio_typed<T: Copy>(f: FileXioFn, payload: T) -> Result<i32, VfsError> {
    const {
        assert!(core::mem::size_of::<T>() <= FXIO_SEND_CAP);
        assert!(core::mem::align_of::<T>() <= 64);
    }
    fxio_init()?;
    FXIO_SEND.with_uncached(|send_uc, send_phys| {
        unsafe { write_volatile(send_uc.cast::<T>(), payload) };
        FXIO_RECV.with_uncached(|recv_uc, recv_phys| {
            FXIO_CLIENT
                .call_bound_uncached(
                    f as i32,
                    send_phys,
                    core::mem::size_of::<T>(),
                    recv_phys,
                    4,
                )
                .map_err(|_| VfsError::IoError)?;
            Ok(unsafe { read_volatile(recv_uc.cast::<i32>()) })
        })
    })
}

pub fn fxio_mount(mountpoint: &str, blockdevice: &str, flags: i32) -> Result<(), VfsError> {
    let mut pkt = FxioMountPkt {
        blockdevice: [0; FXIO_PATH_MAX],
        mountpoint: [0; FXIO_PATH_MAX],
        flags,
    };
    if !copy_fxio_path(blockdevice, &mut pkt.blockdevice)
        || !copy_fxio_path(mountpoint, &mut pkt.mountpoint)
    {
        return Err(VfsError::PathTooLong);
    }
    if call_fxio_typed(FileXioFn::Mount, pkt)? < 0 {
        Err(VfsError::IoError)
    } else {
        Ok(())
    }
}

pub fn fxio_umount(mountpoint: &str) -> Result<(), VfsError> {
    let mut pkt = FxioPathPkt {
        pathname: [0; FXIO_PATH_MAX],
    };
    if !copy_fxio_path(mountpoint, &mut pkt.pathname) {
        return Err(VfsError::PathTooLong);
    }
    if call_fxio_typed(FileXioFn::Umount, pkt)? < 0 {
        Err(VfsError::IoError)
    } else {
        Ok(())
    }
}

pub fn fxio_dopen(path: &str) -> Result<i32, VfsError> {
    let mut pkt = FxioPathPkt {
        pathname: [0; FXIO_PATH_MAX],
    };
    if !copy_fxio_path(path, &mut pkt.pathname) {
        return Err(VfsError::PathTooLong);
    }
    let fd = call_fxio_typed(FileXioFn::Dopen, pkt)?;
    if fd < 0 {
        Err(VfsError::AssetNotFound)
    } else {
        Ok(fd)
    }
}

pub fn fxio_dread(fd: i32, out: &mut IoxDirent) -> Result<bool, VfsError> {
    FXIO_DIRENT.with_uncached(|dir_uc, dir_phys| {
        unsafe { write_volatile(dir_uc, IoxDirent::zeroed()) };
        let res = call_fxio_typed(FileXioFn::Dread, FxioDreadPkt { fd, dirent: dir_phys })?;
        if res <= 0 {
            return Ok(false);
        }
        *out = unsafe { read_volatile(dir_uc) };
        Ok(true)
    })
}

pub fn fxio_dclose(fd: i32) -> Result<(), VfsError> {
    let _ = call_fxio_typed(FileXioFn::Dclose, FxioFdPkt { fd })?;
    Ok(())
}

pub fn fxio_open(path: &str, flags: OpenFlags, mode: i32) -> Result<i32, VfsError> {
    let mut pkt = FxioOpenPkt {
        pathname: [0; FXIO_PATH_MAX],
        flags: flags.bits(),
        mode,
    };
    if !copy_fxio_path(path, &mut pkt.pathname) {
        return Err(VfsError::PathTooLong);
    }
    let fd = call_fxio_typed(FileXioFn::Open, pkt)?;
    if fd < 0 {
        Err(VfsError::AssetNotFound)
    } else {
        Ok(fd)
    }
}

pub fn fxio_close(fd: i32) -> Result<(), VfsError> {
    if call_fxio_typed(FileXioFn::Close, FxioFdPkt { fd })? < 0 {
        Err(VfsError::IoError)
    } else {
        Ok(())
    }
}

pub fn fxio_read(fd: i32, dst: &mut [u8]) -> Result<usize, VfsError> {
    if dst.is_empty() {
        return Ok(0);
    }
    let chunk = dst.len().min(FXIO_CHUNK);
    FXIO_RESTS.with_uncached(|rests_uc, rests_phys| {
        unsafe { write_volatile(rests_uc, FxioRestsPkt::zeroed()) };
        FXIO_IO_BUF.with_uncached(|io_uc_arr, io_phys| {
            let res = call_fxio_typed(
                FileXioFn::Read,
                FxioReadPkt {
                    fd,
                    buffer: io_phys,
                    size: chunk as i32,
                    intr_data: rests_phys,
                },
            )?;
            if res < 0 {
                return Err(VfsError::IoError);
            }
            let rests = unsafe { read_volatile(rests_uc) };
            let dma_start = io_phys as usize;
            let dma_end = dma_start + FXIO_CHUNK;
            if rests.ssize > 0 && rests.sbuf != 0 {
                let d = to_dma_phys_addr(rests.sbuf as usize) as usize;
                let sn = (rests.ssize as usize).min(rests.sbuffer.len());
                if d >= dma_start && d.saturating_add(sn) <= dma_end {
                    let ptr = to_uncached_addr(d) as *mut u8;
                    unsafe { core::ptr::copy_nonoverlapping(rests.sbuffer.as_ptr(), ptr, sn) };
                }
            }
            if rests.esize > 0 && rests.ebuf != 0 {
                let d = to_dma_phys_addr(rests.ebuf as usize) as usize;
                let en = (rests.esize as usize).min(rests.ebuffer.len());
                if d >= dma_start && d.saturating_add(en) <= dma_end {
                    let ptr = to_uncached_addr(d) as *mut u8;
                    unsafe { core::ptr::copy_nonoverlapping(rests.ebuffer.as_ptr(), ptr, en) };
                }
            }
            let n = (res as usize).min(chunk);
            unsafe { core::ptr::copy_nonoverlapping(io_uc_arr.cast::<u8>(), dst.as_mut_ptr(), n) };
            Ok(n)
        })
    })
}

pub fn fxio_write(fd: i32, src: &[u8]) -> Result<usize, VfsError> {
    if src.is_empty() {
        return Ok(0);
    }
    let chunk = src.len().min(FXIO_CHUNK);
    let res = FXIO_IO_BUF.with_uncached(|io_uc_arr, io_phys| {
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), io_uc_arr.cast::<u8>(), chunk) };
        call_fxio_typed(
            FileXioFn::Write,
            FxioWritePkt {
                fd,
                buffer: io_phys,
                size: chunk as i32,
                unaligned_len: 0,
                unaligned_data: [0; 64],
            },
        )
    })?;
    if res < 0 {
        Err(VfsError::IoError)
    } else {
        Ok((res as usize).min(chunk))
    }
}

pub fn fxio_lseek(fd: i32, pos: SeekFrom) -> Result<u32, VfsError> {
    let (whence, offset) = pos.to_whence_and_offset();
    let res = call_fxio_typed(
        FileXioFn::Lseek,
        FxioLseekPkt {
            fd,
            offset: offset as u32,
            whence,
        },
    )?;
    if res < 0 {
        Err(VfsError::IoError)
    } else {
        Ok(res as u32)
    }
}

pub fn fxio_mkdir(path: &str, mode: i32) -> Result<(), VfsError> {
    let mut pkt = FxioMkdirPkt {
        pathname: [0; FXIO_PATH_MAX],
        mode,
    };
    if !copy_fxio_path(path, &mut pkt.pathname) {
        return Err(VfsError::PathTooLong);
    }
    if call_fxio_typed(FileXioFn::Mkdir, pkt)? < 0 {
        Err(VfsError::IoError)
    } else {
        Ok(())
    }
}

pub fn fxio_path_op(op: FileXioFn, path: &str) -> Result<(), VfsError> {
    let mut pkt = FxioPathPkt {
        pathname: [0; FXIO_PATH_MAX],
    };
    if !copy_fxio_path(path, &mut pkt.pathname) {
        return Err(VfsError::PathTooLong);
    }
    if call_fxio_typed(op, pkt)? < 0 {
        Err(VfsError::IoError)
    } else {
        Ok(())
    }
}

pub fn fxio_rename(src: &str, dst: &str) -> Result<(), VfsError> {
    let mut pkt = FxioRenamePkt {
        source: [0; FXIO_PATH_MAX],
        dest: [0; FXIO_PATH_MAX],
    };
    if !copy_fxio_path(src, &mut pkt.source) || !copy_fxio_path(dst, &mut pkt.dest) {
        return Err(VfsError::PathTooLong);
    }
    if call_fxio_typed(FileXioFn::Rename, pkt)? < 0 {
        Err(VfsError::IoError)
    } else {
        Ok(())
    }
}

/// Formats a `FILEXIO` device (e.g. `fxio_format("hdd0:", "", "")` for APA or
/// `fxio_format("pfs0:", "hdd0:part", "")` for PFS).
pub fn fxio_format(dev: &str, blockdev: &str, arg: &[u8]) -> Result<(), VfsError> {
    let dev_b = dev.as_bytes();
    let blk_b = blockdev.as_bytes();
    if dev_b.len() >= FXIO_FORMAT_DEV_MAX
        || blk_b.len() >= FXIO_PATH_MAX
        || arg.len() > FXIO_PATH_MAX
    {
        return Err(VfsError::PathTooLong);
    }
    fxio_init()?;
    let res = FXIO_SEND.with_uncached(|send_uc, send_phys| {
        let sz = core::mem::size_of::<FxioFormatPkt>();
        let pkt = send_uc.cast::<FxioFormatPkt>();
        unsafe {
            core::ptr::write_bytes(send_uc.cast::<u8>(), 0, sz);
            let dev_dst = core::ptr::addr_of_mut!((*pkt).dev).cast::<u8>();
            core::ptr::copy_nonoverlapping(dev_b.as_ptr(), dev_dst, dev_b.len());
            let blk_dst = core::ptr::addr_of_mut!((*pkt).blockdev).cast::<u8>();
            core::ptr::copy_nonoverlapping(blk_b.as_ptr(), blk_dst, blk_b.len());
            if !arg.is_empty() {
                let arg_dst = core::ptr::addr_of_mut!((*pkt).arg).cast::<u8>();
                core::ptr::copy_nonoverlapping(arg.as_ptr(), arg_dst, arg.len());
            }
            write_volatile(core::ptr::addr_of_mut!((*pkt).arglen), arg.len() as i32);
        }
        FXIO_RECV.with_uncached(|recv_uc, recv_phys| {
            FXIO_CLIENT
                .call_bound_uncached(FileXioFn::Format as i32, send_phys, sz, recv_phys, 4)
                .map_err(|_| VfsError::IoError)?;
            Ok(unsafe { read_volatile(recv_uc.cast::<i32>()) })
        })
    })?;
    if res < 0 {
        Err(VfsError::IoError)
    } else {
        Ok(())
    }
}

/// Issues a `FILEXIO` `devctl` with no output buffer (e.g. `HDIOC_STATUS = 0x4807` on `"hdd0:"`)
/// and returns the raw `i32` result from IOP.
pub fn fxio_devctl_ret(name: &str, cmd: i32) -> Result<i32, VfsError> {
    let nb = name.as_bytes();
    if nb.len() >= FXIO_DEVCTL_BUF_MAX {
        return Err(VfsError::PathTooLong);
    }
    fxio_init()?;
    FXIO_SEND.with_uncached(|send_uc, send_phys| {
        let sz = core::mem::size_of::<FxioDevctlPkt>();
        let pkt = send_uc.cast::<FxioDevctlPkt>();
        unsafe {
            core::ptr::write_bytes(send_uc.cast::<u8>(), 0, sz);
            let name_dst = core::ptr::addr_of_mut!((*pkt).name).cast::<u8>();
            core::ptr::copy_nonoverlapping(nb.as_ptr(), name_dst, nb.len());
            write_volatile(core::ptr::addr_of_mut!((*pkt).cmd), cmd);
        }
        FXIO_RECV.with_uncached(|recv_uc, recv_phys| {
            FXIO_CLIENT
                .call_bound_uncached(FileXioFn::Devctl as i32, send_phys, sz, recv_phys, 4)
                .map_err(|_| VfsError::IoError)?;
            Ok(unsafe { read_volatile(recv_uc.cast::<i32>()) })
        })
    })
}

pub struct FxioFileHandle {
    fd: i32,
}

impl FxioFileHandle {
    pub fn open(path: &str, flags: OpenFlags) -> Result<Self, VfsError> {
        let fd = fxio_open(path, flags, 0o666)?;
        Ok(Self { fd })
    }

    #[inline]
    pub fn read(&mut self, dst: &mut [u8]) -> Result<usize, VfsError> {
        fxio_read(self.fd, dst)
    }

    #[inline]
    pub fn write(&mut self, src: &[u8]) -> Result<usize, VfsError> {
        fxio_write(self.fd, src)
    }

    #[inline]
    pub fn seek(&mut self, pos: SeekFrom) -> Result<u32, VfsError> {
        fxio_lseek(self.fd, pos)
    }
}

impl Drop for FxioFileHandle {
    fn drop(&mut self) {
        if self.fd >= 0 {
            let _ = fxio_close(self.fd);
            self.fd = -1;
        }
    }
}
