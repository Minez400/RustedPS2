//! Real PS2 Memory Card SIFRPC driver (`MCMAN`/`MCSERV` & `XMCMAN`/`XMCSERV`, RPC ID `0x8000_0400`).
//!
//! All opcodes, alignments (`align(64)`), parameter structs (`McDescParam`, `McNameParam`,
//! `McEndParamOld`, `McEndParamNew`), and `McDirEntry` (`sceMcTblGetDir`) are derived directly
//! from `ps2dev/ps2sdk` (`ee/rpc/memorycard/src/libmc.c`, `libmc-common.h`, `libmc.h`).

#[cfg(target_arch = "mips")]
pub use crate::mc_rpc_hw as hw;

/// Primary SIO2 Memory Card SIFRPC server ID (`rom0:MCSERV` / `rom0:XMCSERV`).
pub const MCSERV_RPC_ID: u32 = 0x8000_0400;
/// DEV9 flash Memory Card SIFRPC server ID (`xfrom`).
pub const XFROM_RPC_ID: u32 = 0x8000_0480;

pub const MC_MAX_PATH: usize = 1024;

pub mod mc_attr {
    pub const READABLE: u16 = 0x0001;
    pub const WRITEABLE: u16 = 0x0002;
    pub const EXECUTABLE: u16 = 0x0004;
    pub const PROTECTED: u16 = 0x0008;
    pub const FILE: u16 = 0x0010;
    pub const SUBDIR: u16 = 0x0020;
    pub const CLOSED: u16 = 0x0080;
    pub const PDA_EXEC: u16 = 0x0800;
    pub const PS1: u16 = 0x1000;
    pub const HIDDEN: u16 = 0x2000;
    pub const EXISTS: u16 = 0x8000;
    pub const INFO_CREATE: u32 = 0x01;
    pub const INFO_MODIFY: u32 = 0x02;
    pub const INFO_ATTR: u32 = 0x04;
    pub const OPEN_MKDIR_FLAG: i32 = 0x40;
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McType {
    NoCard = 0,
    Ps1 = 1,
    Ps2 = 2,
    PocketStation = 3,
}

impl McType {
    pub const fn from_raw(v: i32) -> Self {
        match v {
            1 => Self::Ps1,
            2 => Self::Ps2,
            3 => Self::PocketStation,
            _ => Self::NoCard,
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McServerKind {
    OldMc = 0,
    XMc = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McRpcOp {
    Init = 0,
    GetInfo = 1,
    Open = 2,
    Close = 3,
    Seek = 4,
    Read = 5,
    Write = 6,
    Flush = 7,
    ChDir = 8,
    GetDir = 9,
    SetInfo = 10,
    Delete = 11,
    Format = 12,
    Unformat = 13,
    GetEntOrEraseBlock = 14,
    ChgPrityOrReadPage = 15,
    CheckBlockOrWritePage = 16,
}

/// Exact `mcRpcCmd[2][17]` lookup table from `ps2sdk/ee/rpc/memorycard/src/libmc.c`.
pub const fn mc_rpc_opcode(kind: McServerKind, op: McRpcOp) -> u8 {
    const OLD_MC: [u8; 17] = [
        0x70, 0x78, 0x71, 0x72, 0x75, 0x73, 0x74, 0x7A, 0x7B, 0x76, 0x7C, 0x79, 0x77, 0x80, 0x7D,
        0x7E, 0x7F,
    ];
    const XMC: [u8; 17] = [
        0xFE, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x0A, 0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11, 0x12,
        0x14, 0x33,
    ];
    match kind {
        McServerKind::OldMc => OLD_MC[op as usize],
        McServerKind::XMc => XMC[op as usize],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McRpcError {
    NotInitialized,
    BindFailed,
    PathTooLong,
    ChangedCard,
    Unformatted,
    FullDevice,
    NoEntry,
    DeniedPermit,
    NotEmpty,
    TooManyHandles,
    IoFailure(i32),
}

impl McRpcError {
    pub const fn from_mc_code(code: i32) -> Self {
        match code {
            -1 => Self::ChangedCard,
            -2 => Self::Unformatted,
            -3 => Self::FullDevice,
            -4 => Self::NoEntry,
            -5 => Self::DeniedPermit,
            -6 => Self::NotEmpty,
            -7 => Self::TooManyHandles,
            other => Self::IoFailure(other),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct McCardInfo {
    pub card_type: McType,
    pub free_clusters: i32,
    pub formatted: bool,
    pub changed_since_last_poll: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct McDateTime {
    pub resv2: u8,
    pub sec: u8,
    pub min: u8,
    pub hour: u8,
    pub day: u8,
    pub month: u8,
    pub year: u16,
}

/// Exact `sceMcTblGetDir` (`64` bytes, `align(64)`) from `ps2sdk/ee/rpc/memorycard/include/libmc.h`.
#[repr(C, align(64))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct McDirEntry {
    pub created: McDateTime,
    pub modified: McDateTime,
    pub file_size_bytes: u32,
    pub attr_file: u16,
    pub reserve1: u16,
    pub reserve2: u32,
    pub pda_apl_no: u32,
    pub entry_name: [u8; 32],
}

impl McDirEntry {
    pub fn name_str(&self) -> &str {
        let len = self
            .entry_name
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.entry_name.len());
        core::str::from_utf8(&self.entry_name[..len]).unwrap_or("")
    }

    #[inline]
    pub const fn is_dir(&self) -> bool {
        (self.attr_file & mc_attr::SUBDIR) != 0
    }
}

/// `mcDescParam_t` (`48` bytes). Pointer fields use `u32` (32-bit EE address).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct McDescParam {
    pub fd: i32,
    pub port: i32,
    pub slot: i32,
    pub size: i32,
    pub offset: i32,
    pub origin: i32,
    pub buffer: u32,
    pub param: u32,
    pub data: [u8; 16],
}

/// `libmc_name_param_stru` (`1044` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct McNameParam {
    pub port: i32,
    pub slot: i32,
    pub flags: i32,
    pub maxent: i32,
    pub ptr: u32,
    pub name: [u8; MC_MAX_PATH],
}

impl Default for McNameParam {
    fn default() -> Self {
        Self {
            port: 0,
            slot: 0,
            flags: 0,
            maxent: 0,
            ptr: 0,
            name: [0; MC_MAX_PATH],
        }
    }
}

/// `mcEndParam_t` (`64` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct McEndParamOld {
    pub val1: i32,
    pub val2: i32,
    pub dest1: u32,
    pub dest2: u32,
    pub src1: [u8; 16],
    pub src2: [u8; 16],
    pub unused: [u8; 16],
}

/// `mcEndParam2_t` (`192` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct McEndParamNew {
    pub val1: i32,
    pub val2: i32,
    pub dest1: u32,
    pub dest2: u32,
    pub src1: [u8; 64],
    pub src2: [u8; 64],
    pub formatted: i32,
    pub unused: [u8; 44],
}

impl Default for McEndParamNew {
    fn default() -> Self {
        Self {
            val1: 0,
            val2: 0,
            dest1: 0,
            dest2: 0,
            src1: [0; 64],
            src2: [0; 64],
            formatted: 0,
            unused: [0; 44],
        }
    }
}

/// `mcRpcStat_t` (`12` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct McRpcStat {
    pub result: i32,
    pub mcserv_version: u32,
    pub mcman_version: u32,
}

pub fn copy_mc_path(path: &str, dst: &mut [u8; MC_MAX_PATH]) -> Result<(), McRpcError> {
    let bytes = path.as_bytes();
    if bytes.len() >= MC_MAX_PATH {
        return Err(McRpcError::PathTooLong);
    }
    dst.fill(0);
    dst[..bytes.len()].copy_from_slice(bytes);
    Ok(())
}

/// Strips POSIX flags unsupported by PS2 `MCMAN`/`XMCMAN` (notably `O_TRUNC = 0x0400`).
/// Preserves `OPEN_MKDIR_FLAG (0x0040)` and `O_CREAT (0x0200)`.
#[inline]
pub const fn sanitize_mc_open_flags(mode: i32) -> i32 {
    mode & !0x0400
}

/// Computes `size_aligned`, `origin_unaligned_head`, `aligned_ptr_offset` matching `libmc.c:574-589`.
pub fn split_write_alignment(addr: usize, len: usize) -> (i32, i32, usize) {
    if len < 17 {
        (0, len as i32, 0)
    } else {
        let mis = (16 - (addr & 0xF)) & 0xF;
        ((len - mis) as i32, mis as i32, mis)
    }
}
