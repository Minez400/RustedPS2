//! Pure-Rust `#![no_std]` EE SIFCMD, SIFRPC, and IOP `LOADFILE` client (`0x8000_0006`).
//! Struct layouts, packet IDs, and handshake sequences verified against `ps2sdk`:
//! `common/include/sifrpc-common.h`, `common/include/loadfile-common.h`,
//! `ee/kernel/src/sifcmd.c`, `ee/kernel/src/sifrpc.c`, and `ee/kernel/src/loadfile.c`.

use crate::sif::SifCmdHeader;

#[cfg(target_arch = "mips")]
pub use crate::sif_rpc_hw::hw;

pub const RPC_PACKET_SIZE: usize = 64;
pub const PACKET_F_ALLOC: i32 = 0x01;
pub const LF_PATH_MAX: usize = 252;
pub const LF_ARG_MAX: usize = 252;
pub const LF_F_MOD_LOAD: i32 = 0;

/// Client RPC request header (`t_SifRpcHeader` in `sifrpc-common.h`, 16 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifRpcHeader {
    pub pkt_addr: u32,
    pub rpc_id: u32,
    pub sema_id: i32,
    pub mode: u32,
}

/// Client RPC binding handle (`t_SifRpcClientData` in `sifrpc-common.h`, 40 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifRpcClientData {
    pub hdr: SifRpcHeader,
    pub command: u32,
    pub buf: u32,
    pub cbuf: u32,
    pub end_function: u32,
    pub end_param: u32,
    pub server: u32,
}

/// Common RPC packet prefix (`t_SifRpcPktHeader`, 28 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifRpcPktHeader {
    pub sifcmd: SifCmdHeader,
    pub rec_id: i32,
    pub pkt_addr: u32,
    pub rpc_id: i32,
}

/// RPC server bind packet (`t_SifRpcBindPkt`, 36 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifRpcBindPkt {
    pub sifcmd: SifCmdHeader,
    pub rec_id: i32,
    pub pkt_addr: u32,
    pub rpc_id: i32,
    pub cd: u32,
    pub sid: u32,
}

/// RPC call packet (`t_SifRpcCallPkt`, 56 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifRpcCallPkt {
    pub sifcmd: SifCmdHeader,
    pub rec_id: i32,
    pub pkt_addr: u32,
    pub rpc_id: i32,
    pub cd: u32,
    pub rpc_number: i32,
    pub send_size: i32,
    pub recvbuf: u32,
    pub recv_size: i32,
    pub rmode: i32,
    pub sd: u32,
}

/// RPC completion packet sent from IOP (`t_SifRpcRendPkt`, 48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifRpcRendPkt {
    pub sifcmd: SifCmdHeader,
    pub rec_id: i32,
    pub pkt_addr: u32,
    pub rpc_id: i32,
    pub cd: u32,
    pub cid: u32,
    pub sd: u32,
    pub buf: u32,
    pub cbuf: u32,
}

/// IOP -> EE remote data pull packet (`t_SifRpcOtherDataPkt`, 44 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SifRpcOtherDataPkt {
    pub sifcmd: SifCmdHeader,
    pub rec_id: i32,
    pub pkt_addr: u32,
    pub rpc_id: i32,
    pub recvbuf: u32,
    pub src: u32,
    pub dest: u32,
    pub size: i32,
}

/// IOP module load argument & return payload (`struct _lf_module_load_arg`, 512 bytes,
/// 64-byte aligned so it never shares an EE D-Cache line with adjacent `.bss` variables).
#[repr(C, align(64))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadFileModuleArg {
    pub arg_len_or_result: i32,
    pub modres: i32,
    pub path: [u8; LF_PATH_MAX],
    pub args: [u8; LF_ARG_MAX],
}

impl LoadFileModuleArg {
    pub const fn zeroed() -> Self {
        Self {
            arg_len_or_result: 0,
            modres: 0,
            path: [0u8; LF_PATH_MAX],
            args: [0u8; LF_ARG_MAX],
        }
    }
}

/// Errors returned by EE SIFRPC / LoadFile operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SifError {
    IopNotReady,
    RpcInitTimeout,
    DmacHandlerFailed,
    PacketExhausted,
    SemaphoreFailed,
    DmaFailed,
    BindTimeout,
    NotBound,
    ModuleLoadFailed(i32),
}

/// Populates a 512-byte `_lf_module_load_arg` payload safely on both host and EE.
pub fn build_loadfile_module_arg(path: &str, args: &str) -> LoadFileModuleArg {
    let mut out = LoadFileModuleArg::zeroed();
    let pbytes = path.as_bytes();
    let plen = pbytes.len().min(LF_PATH_MAX - 1);
    out.path[..plen].copy_from_slice(&pbytes[..plen]);
    out.path[plen] = 0;

    if !args.is_empty() {
        let abytes = args.as_bytes();
        let alen = abytes.len().min(LF_ARG_MAX);
        out.args[..alen].copy_from_slice(&abytes[..alen]);
        out.arg_len_or_result = alen as i32;
    }
    out
}

/// Result returned by `LoadFile` `LF_F_MOD_LOAD`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadModuleResult {
    pub module_id: i32,
    pub modres: i32,
}
