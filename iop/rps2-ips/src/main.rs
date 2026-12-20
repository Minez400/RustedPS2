#![no_std]
#![no_main]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

//! RustedPS2 Pure-Rust Network SIF RPC Bridge (`rps2-ips.irx`).
//!
//! Replaces legacy small-buffer socket RPC bridges with a clean, bounds-checked 4 KB burst
//! transport (`FastSend = 23`, `FastRecv = 24`, `QueryCaps = 22`) while preserving full wire
//! compatibility for socket setup, `select`, interface configuration, and DNS lookup.

use core::ffi::c_void;
use core::panic::PanicInfo;
use core::ptr;

use ps2_iop::kernel::{IopThreadParam, SifRpcQueueSlot, SifRpcServerSlot, TH_ATTR_C};
use ps2_iop::ring::RPS2_PROTO_MAGIC;
use ps2_iop::sync::DmaStatic;
use ps2_iop::{version_bcd, ModuleStatus};

ps2_iop::iop_module!(b"rps2_ips\0", 1, 0);
ps2_iop::use_thbase!();
ps2_iop::use_sifcmd!();
ps2_iop::use_stdio!();

mod ipstack {
    use core::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct TimeVal {
        pub tv_sec: i32,
        pub tv_usec: i32,
    }

    #[repr(C)]
    pub struct HostEnt {
        pub h_name: *const u8,
        pub h_aliases: *const *const u8,
        pub h_addrtype: i32,
        pub h_length: i32,
        pub h_addr_list: *const *const u8,
    }

    ps2_iop::iop_import_lib!(
        lib = "ps2ip",
        version = 0x0206,
        ascii8 = "ps2ip\\0\\0\\0",
        fns = [
            5  => pub fn net_bind(s: i32, name: *const c_void, namelen: i32) -> i32;
            6  => pub fn net_close(s: i32) -> i32;
            7  => pub fn net_connect(s: i32, name: *const c_void, namelen: i32) -> i32;
            8  => pub fn net_listen(s: i32, backlog: i32) -> i32;
            9  => pub fn net_recv(s: i32, mem: *mut c_void, len: usize, flags: u32) -> i32;
            11 => pub fn net_send(s: i32, data: *const c_void, size: usize, flags: u32) -> i32;
            13 => pub fn net_socket(domain: i32, sock_type: i32, protocol: i32) -> i32;
            14 => pub fn net_select(
                maxfdp1: i32,
                readset: *mut c_void,
                writeset: *mut c_void,
                exceptset: *mut c_void,
                timeout: *mut TimeVal,
            ) -> i32;
            20 => pub fn net_setconfig(ip_info: *const c_void) -> i32;
            21 => pub fn net_getconfig(netif_name: *const u8, ip_info: *mut c_void) -> i32;
            48 => pub fn net_gethostbyname(name: *const u8) -> *const HostEnt;
            53 => pub fn net_dns_getserver(numdns: u8) -> *const [u8; 4];
        ]
    );
}

const NET_RPC_SID: u32 = 0x0B01_25F2;
const FAST_HDR_BYTES: usize = 16;
const FAST_BURST_MAX: usize = 4096;
const RPC_BUF_BYTES: usize = FAST_HDR_BYTES + FAST_BURST_MAX;

const OP_BIND: i32 = 2;
const OP_DISCONNECT: i32 = 3;
const OP_CONNECT: i32 = 4;
const OP_LISTEN: i32 = 5;
const OP_SOCKET: i32 = 10;
const OP_SETCONFIG: i32 = 11;
const OP_GETCONFIG: i32 = 12;
const OP_SELECT: i32 = 13;
const OP_GETHOSTBYNAME: i32 = 19;
const OP_DNS_GETSERVER: i32 = 21;
const OP_QUERY_CAPS: i32 = 22;
const OP_FAST_SEND: i32 = 23;
const OP_FAST_RECV: i32 = 24;

#[repr(C)]
#[derive(Clone, Copy)]
struct SocketReq {
    domain: i32,
    sock_type: i32,
    protocol: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ListenReq {
    s: i32,
    backlog: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AddrCmdReq {
    socket: i32,
    sockaddr: [u8; 16],
    len: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SelectReq {
    maxfdp1_or_result: i32,
    timeout_p: u32,
    timeout_sec: i32,
    timeout_usec: i32,
    readset_p: u32,
    writeset_p: u32,
    exceptset_p: u32,
    readset: [u8; 2],
    writeset: [u8; 2],
    exceptset: [u8; 2],
    _pad: [u8; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct HostByNameReply {
    result: i32,
    h_addrtype: i16,
    h_length: i16,
    h_addr: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CapsReply {
    magic: u32,
    max_burst: u32,
    version_bcd: u16,
    flags: u16,
    reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FastIoHdr {
    socket_or_res: i32,
    len: i32,
    flags: u32,
    reserved: u32,
}

#[repr(C, align(16))]
struct RpcBuf([u8; RPC_BUF_BYTES]);

static RPC_QUEUE: DmaStatic<SifRpcQueueSlot> = DmaStatic::new(SifRpcQueueSlot::zeroed());
static RPC_SERVER: DmaStatic<SifRpcServerSlot> = DmaStatic::new(SifRpcServerSlot::zeroed());
static RPC_BUF: DmaStatic<RpcBuf> = DmaStatic::new(RpcBuf([0; RPC_BUF_BYTES]));

#[inline]
unsafe fn write_i32_reply(buf: *mut u8, val: i32) -> *mut c_void {
    unsafe {
        ptr::write(buf.cast::<i32>(), val);
    }
    buf.cast()
}

extern "C" fn rpc_handler(func_id: i32, data: *mut c_void, size: i32) -> *mut c_void {
    let buf = RPC_BUF.as_ptr().cast::<u8>();
    if data.is_null() || size < 0 {
        return unsafe { write_i32_reply(buf, -1) };
    }
    let rx_size = (size as usize).min(RPC_BUF_BYTES);

    #[cfg(target_arch = "mips")]
    unsafe {
        use core::mem::size_of;
        match func_id {
            OP_SOCKET => {
                if rx_size < size_of::<SocketReq>() {
                    return write_i32_reply(buf, -1);
                }
                let req = ptr::read(data.cast::<SocketReq>());
                let res = ipstack::net_socket(req.domain, req.sock_type, req.protocol);
                write_i32_reply(buf, res)
            }
            OP_BIND => {
                if rx_size < size_of::<AddrCmdReq>() {
                    return write_i32_reply(buf, -1);
                }
                let req = ptr::read_unaligned(data.cast::<AddrCmdReq>());
                if !(0..=16).contains(&req.len) {
                    return write_i32_reply(buf, -1);
                }
                let res = ipstack::net_bind(req.socket, req.sockaddr.as_ptr().cast(), req.len);
                write_i32_reply(buf, res)
            }
            OP_CONNECT => {
                if rx_size < size_of::<AddrCmdReq>() {
                    return write_i32_reply(buf, -1);
                }
                let req = ptr::read_unaligned(data.cast::<AddrCmdReq>());
                if !(0..=16).contains(&req.len) {
                    return write_i32_reply(buf, -1);
                }
                let res = ipstack::net_connect(req.socket, req.sockaddr.as_ptr().cast(), req.len);
                write_i32_reply(buf, res)
            }
            OP_LISTEN => {
                if rx_size < size_of::<ListenReq>() {
                    return write_i32_reply(buf, -1);
                }
                let req = ptr::read(data.cast::<ListenReq>());
                let res = ipstack::net_listen(req.s, req.backlog);
                write_i32_reply(buf, res)
            }
            OP_DISCONNECT => {
                if rx_size < size_of::<i32>() {
                    return write_i32_reply(buf, -1);
                }
                let sock = ptr::read(data.cast::<i32>());
                let res = ipstack::net_close(sock);
                write_i32_reply(buf, res)
            }
            OP_GETCONFIG => {
                let mut name = [0u8; 8];
                let take = rx_size.min(7);
                if take > 0 {
                    ptr::copy_nonoverlapping(data.cast::<u8>(), name.as_mut_ptr(), take);
                }
                ptr::write_bytes(buf, 0, 32);
                let _ = ipstack::net_getconfig(name.as_ptr(), buf.cast());
                buf.cast()
            }
            OP_SETCONFIG => {
                if rx_size < 32 {
                    return write_i32_reply(buf, -1);
                }
                let res = ipstack::net_setconfig(data.cast());
                write_i32_reply(buf, res)
            }
            OP_SELECT => {
                if rx_size < size_of::<SelectReq>() {
                    return write_i32_reply(buf, -1);
                }
                let mut req = ptr::read_unaligned(data.cast::<SelectReq>());
                if !(0..=16).contains(&req.maxfdp1_or_result) {
                    req.maxfdp1_or_result = -1;
                    ptr::write(buf.cast::<SelectReq>(), req);
                    return buf.cast();
                }
                let mut tv = ipstack::TimeVal {
                    tv_sec: req.timeout_sec.max(0),
                    tv_usec: req.timeout_usec.clamp(0, 999_999),
                };
                let tv_ptr = if req.timeout_p != 0 {
                    &mut tv as *mut ipstack::TimeVal
                } else {
                    ptr::null_mut()
                };
                let r_ptr = if req.readset_p != 0 {
                    req.readset.as_mut_ptr().cast()
                } else {
                    ptr::null_mut()
                };
                let w_ptr = if req.writeset_p != 0 {
                    req.writeset.as_mut_ptr().cast()
                } else {
                    ptr::null_mut()
                };
                let e_ptr = if req.exceptset_p != 0 {
                    req.exceptset.as_mut_ptr().cast()
                } else {
                    ptr::null_mut()
                };
                req.maxfdp1_or_result =
                    ipstack::net_select(req.maxfdp1_or_result, r_ptr, w_ptr, e_ptr, tv_ptr);
                ptr::write(buf.cast::<SelectReq>(), req);
                buf.cast()
            }
            OP_GETHOSTBYNAME => {
                let mut reply = HostByNameReply {
                    result: -1,
                    h_addrtype: 0,
                    h_length: 0,
                    h_addr: [0; 4],
                };
                let mut host_buf = [0u8; 256];
                let take = rx_size.min(host_buf.len() - 1);
                if take > 0 {
                    ptr::copy_nonoverlapping(data.cast::<u8>(), host_buf.as_mut_ptr(), take);
                    let he_ptr = ipstack::net_gethostbyname(host_buf.as_ptr());
                    if !he_ptr.is_null() {
                        let he = &*he_ptr;
                        if !he.h_addr_list.is_null() {
                            let first = *he.h_addr_list;
                            if !first.is_null() && he.h_length == 4 {
                                reply.result = 0;
                                reply.h_addrtype = he.h_addrtype as i16;
                                reply.h_length = 4;
                                ptr::copy_nonoverlapping(first, reply.h_addr.as_mut_ptr(), 4);
                            }
                        }
                    }
                }
                ptr::write(buf.cast::<HostByNameReply>(), reply);
                buf.cast()
            }
            OP_DNS_GETSERVER => {
                let idx = if rx_size > 0 {
                    ptr::read(data.cast::<u8>())
                } else {
                    0
                };
                let mut ip = [0u8; 4];
                let p = ipstack::net_dns_getserver(idx);
                if !p.is_null() {
                    ip = *p;
                }
                ptr::copy_nonoverlapping(ip.as_ptr(), buf, 4);
                buf.cast()
            }
            OP_QUERY_CAPS => {
                let caps = CapsReply {
                    magic: RPS2_PROTO_MAGIC,
                    max_burst: FAST_BURST_MAX as u32,
                    version_bcd: version_bcd(1, 0),
                    flags: 0,
                    reserved: 0,
                };
                ptr::write(buf.cast::<CapsReply>(), caps);
                buf.cast()
            }
            OP_FAST_SEND => {
                if rx_size < FAST_HDR_BYTES {
                    return write_i32_reply(buf, -1);
                }
                let hdr = ptr::read(data.cast::<FastIoHdr>());
                if hdr.len <= 0 {
                    return write_i32_reply(buf, 0);
                }
                let avail = rx_size - FAST_HDR_BYTES;
                let n = (hdr.len as usize).min(FAST_BURST_MAX).min(avail);
                let payload_ptr = data.cast::<u8>().add(FAST_HDR_BYTES);
                let res = ipstack::net_send(hdr.socket_or_res, payload_ptr.cast(), n, hdr.flags);
                write_i32_reply(buf, res)
            }
            OP_FAST_RECV => {
                if rx_size < FAST_HDR_BYTES {
                    return write_i32_reply(buf, -1);
                }
                let hdr = ptr::read(data.cast::<FastIoHdr>());
                let want = if hdr.len <= 0 {
                    0
                } else {
                    (hdr.len as usize).min(FAST_BURST_MAX)
                };
                let dst_ptr = buf.add(FAST_HDR_BYTES);
                let res = if want == 0 {
                    0
                } else {
                    ipstack::net_recv(hdr.socket_or_res, dst_ptr.cast(), want, hdr.flags)
                };
                let out_hdr = FastIoHdr {
                    socket_or_res: res,
                    len: if res > 0 { res } else { 0 },
                    flags: 0,
                    reserved: 0,
                };
                ptr::write(buf.cast::<FastIoHdr>(), out_hdr);
                buf.cast()
            }
            _ => write_i32_reply(buf, -1),
        }
    }

    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (func_id, rx_size);
        unsafe { write_i32_reply(buf, -1) }
    }
}

extern "C" fn ips_server_thread(_arg: *mut c_void) {
    #[cfg(target_arch = "mips")]
    unsafe {
        let thid = thbase::get_thread_id();
        let q = (*RPC_QUEUE.as_ptr()).as_mut_ptr();
        let srv = (*RPC_SERVER.as_ptr()).as_mut_ptr();
        let buf = RPC_BUF.as_ptr().cast::<c_void>();
        sifcmd::sif_init_rpc(0);
        sifcmd::sif_set_rpc_queue(q, thid);
        sifcmd::sif_register_rpc(
            srv,
            NET_RPC_SID,
            rpc_handler,
            buf,
            ptr::null_mut(),
            ptr::null_mut(),
            q,
        );
        sifcmd::sif_rpc_loop(q);
    }
}

#[no_mangle]
#[link_section = ".text.startup"]
pub extern "C" fn _start(_argc: i32, _argv: *const *const u8) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        let param = IopThreadParam {
            attr: TH_ATTR_C,
            option: 0,
            entry: ips_server_thread,
            stack_size: 8192,
            priority: 0x20,
        };
        let thid = thbase::create_thread(&param);
        if thid <= 0 {
            return ModuleStatus::NoResident.as_raw();
        }
        if thbase::start_thread(thid, ptr::null_mut()) != 0 {
            let _ = thbase::delete_thread(thid);
            return ModuleStatus::NoResident.as_raw();
        }
        let _ = stdio::iop_printf(
            c"[rps2_ips] resident v1.00 (sid=0x%08X, fast_burst=%u B)\n".as_ptr().cast(),
            NET_RPC_SID,
            FAST_BURST_MAX as u32,
        );
    }
    ModuleStatus::Resident.as_raw()
}

#[panic_handler]
fn panic_halt(_info: &PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
