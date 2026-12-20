//! High-level PlayStation 2 Memory Card (`mc0:` / `mc1:`) & OSDSYS Icon facade (`ps2::mc`).

#[cfg(not(target_arch = "mips"))]
pub use crate::mc_slot::clear_host_saves;
pub use crate::mc_slot::{
    crc32_ieee, decode_save_frame, decode_save_frame_any, encode_save_frame, is_valid_slot_id,
    load_slot, probe_mc_port, probe_mc_status, save_slot, SaveBackend, SaveError, SaveSlot,
    SaveSlotStatus, SAVE_HEADER_BYTES, SAVE_MAGIC, SAVE_MAX_SLOT_BYTES,
};
pub use ps2_io::fileio::{OpenFlags, SeekFrom};
pub use ps2_io::mc::{decode_save_packet, encode_save_packet, McError};
pub use ps2_io::mc_icon::{
    ascii_to_sjis_title, stream_cube_icon, write_cube_icon, write_static_icon, McIconError,
    McIconSys, McIconType, ICON_SYS_SIZE,
};
pub use ps2_io::mc_rpc::{
    mc_attr, McCardInfo, McDateTime, McDirEntry, McRpcError, McServerKind, McType,
};

/// Handle to a Memory Card port (`0` = `mc0:`, `1` = `mc1:`) and multitap slot (`0..=3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct McPort {
    pub port: i32,
    pub slot: i32,
}

impl McPort {
    pub const SLOT0: Self = Self { port: 0, slot: 0 };
    pub const SLOT1: Self = Self { port: 1, slot: 0 };

    #[inline]
    pub const fn new(port: i32, slot: i32) -> Self {
        Self { port, slot }
    }

    pub fn init(&self) -> Result<McServerKind, McRpcError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::mc_rpc::hw::mc_init()
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Err(McRpcError::NotInitialized)
        }
    }

    pub fn info(&self) -> Result<McCardInfo, McRpcError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::mc_rpc::hw::mc_get_info(self.port, self.slot)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Err(McRpcError::NotInitialized)
        }
    }

    pub fn mkdir(&self, path: &str) -> Result<(), McRpcError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::mc_rpc::hw::mc_mkdir(self.port, self.slot, path)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = path;
            Err(McRpcError::NotInitialized)
        }
    }

    pub fn list_dir(&self, pattern: &str, out: &mut [McDirEntry]) -> Result<usize, McRpcError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::mc_rpc::hw::mc_get_dir(self.port, self.slot, pattern, out)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (pattern, out);
            Err(McRpcError::NotInitialized)
        }
    }

    pub fn delete(&self, path: &str) -> Result<(), McRpcError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::mc_rpc::hw::mc_delete(self.port, self.slot, path)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = path;
            Err(McRpcError::NotInitialized)
        }
    }

    pub fn format(&self) -> Result<(), McRpcError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::mc_rpc::hw::mc_format(self.port, self.slot)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Err(McRpcError::NotInitialized)
        }
    }

    pub fn open(&self, path: &str, flags: OpenFlags) -> Result<McSaveFile, McRpcError> {
        #[cfg(target_arch = "mips")]
        {
            let fd = ps2_io::mc_rpc::hw::mc_open(self.port, self.slot, path, flags.bits())?;
            Ok(McSaveFile { fd })
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (path, flags);
            Err(McRpcError::NotInitialized)
        }
    }

    /// Writes both `icon.sys` and a 3D `.ico` icon inside `dir_path` (creating the folder if missing).
    pub fn write_save_icon(
        &self,
        dir_path: &str,
        icon_sys: &McIconSys,
        ico_bytes: &[u8],
    ) -> Result<(), McRpcError> {
        let _ = self.mkdir(dir_path);
        let mut path_buf = [0u8; 256];
        // PS2 MCMAN/XMCMAN does not support O_TRUNC: delete first, then open with WRONLY | CREAT.
        let write_flags = OpenFlags::WRONLY.or(OpenFlags::CREAT);
        {
            let sys_path = join_mc_path(dir_path, "icon.sys", &mut path_buf)?;
            let _ = self.delete(sys_path);
            let mut f = self.open(sys_path, write_flags)?;
            let _ = f.write_all(&icon_sys.to_bytes())?;
        }
        let ico_path = join_mc_path(dir_path, icon_sys.view_name(), &mut path_buf)?;
        let _ = self.delete(ico_path);
        let mut f = self.open(ico_path, write_flags)?;
        let _ = f.write_all(ico_bytes)?;
        Ok(())
    }

    /// Writes `icon.sys` and streams a generated solid-color 3D cube `.ico` directly to Memory Card
    /// using only a small scratch buffer (`>= 1024` bytes) instead of a 34 KB static `.bss` buffer.
    pub fn write_cube_save_icon(
        &self,
        dir_path: &str,
        icon_sys: &McIconSys,
        rgba_color: [u8; 4],
        scratch: &mut [u8],
    ) -> Result<(), McRpcError> {
        let _ = self.mkdir(dir_path);
        let mut path_buf = [0u8; 256];
        let write_flags = OpenFlags::WRONLY.or(OpenFlags::CREAT);
        {
            let sys_path = join_mc_path(dir_path, "icon.sys", &mut path_buf)?;
            let _ = self.delete(sys_path);
            let mut f = self.open(sys_path, write_flags)?;
            let _ = f.write_all(&icon_sys.to_bytes())?;
        }
        let ico_path = join_mc_path(dir_path, icon_sys.view_name(), &mut path_buf)?;
        let _ = self.delete(ico_path);
        let mut f = self.open(ico_path, write_flags)?;
        stream_cube_icon(rgba_color, scratch, |chunk| f.write_all(chunk).map(|_| ())).map_err(
            |e| match e {
                Ok(_) => McRpcError::IoFailure(-1),
                Err(io_err) => io_err,
            },
        )?;
        Ok(())
    }
}

fn join_mc_path<'a>(dir: &str, leaf: &str, buf: &'a mut [u8; 256]) -> Result<&'a str, McRpcError> {
    let trimmed = dir.trim_end_matches('/');
    let db = trimmed.as_bytes();
    let lb = leaf.trim_start_matches('/').as_bytes();
    if db.len() + 1 + lb.len() >= buf.len() {
        return Err(McRpcError::PathTooLong);
    }
    buf[..db.len()].copy_from_slice(db);
    buf[db.len()] = b'/';
    buf[db.len() + 1..db.len() + 1 + lb.len()].copy_from_slice(lb);
    core::str::from_utf8(&buf[..db.len() + 1 + lb.len()]).map_err(|_| McRpcError::PathTooLong)
}

/// RAII Memory Card file handle backed by `MCSERV` (`mcClose` runs automatically on `Drop`).
pub struct McSaveFile {
    fd: i32,
}

impl McSaveFile {
    #[inline]
    pub const fn raw_fd(&self) -> i32 {
        self.fd
    }

    pub fn seek(&mut self, pos: SeekFrom) -> Result<i32, McRpcError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::mc_rpc::hw::mc_seek(self.fd, pos)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = pos;
            Err(McRpcError::NotInitialized)
        }
    }

    pub fn read(&mut self, dst: &mut [u8]) -> Result<usize, McRpcError> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::mc_rpc::hw::mc_read(self.fd, dst)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = dst;
            Err(McRpcError::NotInitialized)
        }
    }

    pub fn write_all(&mut self, src: &[u8]) -> Result<usize, McRpcError> {
        #[cfg(target_arch = "mips")]
        {
            let mut rem = src;
            let mut total = 0usize;
            while !rem.is_empty() {
                let n = ps2_io::mc_rpc::hw::mc_write(self.fd, rem)?;
                if n == 0 {
                    return Err(McRpcError::FullDevice);
                }
                total += n;
                rem = &rem[n..];
            }
            ps2_io::mc_rpc::hw::mc_flush(self.fd)?;
            Ok(total)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = src;
            Err(McRpcError::NotInitialized)
        }
    }
}

impl Drop for McSaveFile {
    fn drop(&mut self) {
        #[cfg(target_arch = "mips")]
        {
            let _ = ps2_io::mc_rpc::hw::mc_close(self.fd);
        }
    }
}
