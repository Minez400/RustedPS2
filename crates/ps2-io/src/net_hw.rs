//! PlayStation 2 MIPS SIFRPC implementation for `PS2IPS` (`0x0B01_25F2`).

use core::ptr::{read_volatile, write_volatile};

use ps2_hal::mmio::{to_dma_phys_addr, to_uncached_addr};
use ps2_hal::syscall::{flush_cache, spin_nops, CacheOp};

use super::*;
use crate::sif_rpc::hw::{
    iop_reboot_count, sif_bind_rpc, sif_call_rpc, sif_init_rpc, CacheLine, SyncCell,
};
use crate::sif_rpc::{SifRpcClientData, SifRpcHeader};

#[repr(C, align(64))]
struct AlignedCd(SifRpcClientData);

#[repr(C, align(64))]
union NetRpcBuf {
    result: i32,
    s: i32,
    socket: SocketPkt,
    listen: ListenPkt,
    cmd: CmdPkt,
    recv: RecvPkt,
    send: SendPkt,
    select: SelectPkt,
    ip_info: IpConfig,
    netif_name: [u8; 8],
    hostname: [u8; 256],
    hostent: GetHostByNameResPkt,
    numdns: u8,
    dns_server: DnsGetServerResPkt,
    raw: [u8; 256],
}

#[repr(C, align(64))]
struct AlignedRests(RestsPkt);

const FAST_HDR_SIZE: usize = core::mem::size_of::<FastIoHdr>();
const FAST_BUF_BYTES: usize = FAST_HDR_SIZE + RPS2_IPS_FAST_MAX;

#[repr(C, align(64))]
struct AlignedFastBuf([u8; FAST_BUF_BYTES]);

static NET_CD: SyncCell<AlignedCd> = SyncCell::new(AlignedCd(SifRpcClientData {
    hdr: SifRpcHeader {
        pkt_addr: 0,
        rpc_id: 0,
        sema_id: -1,
        mode: 0,
    },
    command: 0,
    buf: 0,
    cbuf: 0,
    end_function: 0,
    end_param: 0,
    server: 0,
}));
static NET_EPOCH: SyncCell<CacheLine<u32>> = SyncCell::new(CacheLine(u32::MAX));
static NET_FAST_BURST: SyncCell<CacheLine<u32>> = SyncCell::new(CacheLine(0));
static NET_BUF: SyncCell<NetRpcBuf> = SyncCell::new(NetRpcBuf { raw: [0; 256] });
static NET_FAST_BUF: SyncCell<AlignedFastBuf> = SyncCell::new(AlignedFastBuf([0; FAST_BUF_BYTES]));
#[repr(C, align(64))]
struct AlignedLegacyRecvBounce([u8; 1024]);

static NET_LEGACY_RECV_BOUNCE: SyncCell<AlignedLegacyRecvBounce> =
    SyncCell::new(AlignedLegacyRecvBounce([0; 1024]));

static NET_RESTS: SyncCell<AlignedRests> = SyncCell::new(AlignedRests(RestsPkt {
    ssize: 0,
    esize: 0,
    sbuf: 0,
    ebuf: 0,
    sbuffer: [0; 64],
    ebuffer: [0; 64],
}));

/// Returns the negotiated native `rps2-ips.irx` burst limit (`0` when running on a legacy bridge).
pub fn ps2ips_fast_burst_limit() -> usize {
    let uc = to_uncached_addr(NET_FAST_BURST.get() as usize) as *const u32;
    unsafe { read_volatile(uc) as usize }
}

fn probe_native_caps() {
    let cap_uc = to_uncached_addr(NET_FAST_BURST.get() as usize) as *mut u32;
    let buf_uc = to_uncached_addr(NET_BUF.get() as usize) as *mut Rps2IpsCaps;
    unsafe {
        write_volatile(cap_uc, 0);
        write_volatile(buf_uc, Rps2IpsCaps::default());
    }
    if call_net(Ps2IpsFn::QueryCaps, 16, core::mem::size_of::<Rps2IpsCaps>()).is_ok() {
        let caps = unsafe { read_volatile(buf_uc) };
        if caps.magic == ps2_iop::ring::RPS2_PROTO_MAGIC && caps.max_burst >= 512 {
            let clamped = (caps.max_burst as usize).min(RPS2_IPS_FAST_MAX) as u32;
            unsafe { write_volatile(cap_uc, clamped) };
        }
    }
}

pub fn net_init() -> Result<(), NetError> {
    if super::native_hw::is_native_active() {
        return Ok(());
    }
    let epoch = iop_reboot_count();
    let ep_uc = to_uncached_addr(NET_EPOCH.get() as usize) as *mut u32;
    let cd_uc = to_uncached_addr(NET_CD.get() as usize) as *mut SifRpcClientData;
    if unsafe { read_volatile(ep_uc) == epoch && (*cd_uc).server != 0 } {
        return Ok(());
    }
    sif_init_rpc().map_err(|_| NetError::BindFailed)?;
    for _ in 0..8192 {
        if sif_bind_rpc(cd_uc, PS2IP_IRX_ID).map_err(|_| NetError::BindFailed)? {
            unsafe { write_volatile(ep_uc, epoch) };
            probe_native_caps();
            return Ok(());
        }
        spin_nops();
    }
    Err(NetError::BindFailed)
}

fn call_net(fn_id: Ps2IpsFn, send_len: usize, recv_len: usize) -> Result<i32, NetError> {
    flush_cache(CacheOp::WritebackDcache);
    let cd_uc = to_uncached_addr(NET_CD.get() as usize) as *const SifRpcClientData;
    let phys = to_dma_phys_addr(NET_BUF.get() as usize);
    sif_call_rpc(cd_uc, fn_id as i32, phys, send_len, phys, recv_len)
        .map_err(|_| NetError::IoFailed)?;
    flush_cache(CacheOp::WritebackDcache);
    let res_uc = to_uncached_addr(NET_BUF.get() as usize) as *const i32;
    Ok(unsafe { read_volatile(res_uc) })
}

pub fn ps2ips_socket(kind: SocketKind) -> Result<i32, NetError> {
    if super::native_hw::is_native_active() {
        return super::native_hw::native_socket(kind);
    }
    net_init()?;
    let uc = to_uncached_addr(NET_BUF.get() as usize) as *mut SocketPkt;
    unsafe {
        write_volatile(
            uc,
            SocketPkt {
                domain: i32::from(AF_INET),
                sock_type: kind.sock_type(),
                protocol: 0,
            },
        );
    }
    let s = call_net(Ps2IpsFn::Socket, core::mem::size_of::<SocketPkt>(), 4)?;
    if s < 0 {
        Err(NetError::SocketFailed)
    } else {
        Ok(s)
    }
}

pub fn ps2ips_connect(s: i32, addr: SocketAddrV4) -> Result<(), NetError> {
    if super::native_hw::is_native_active() {
        return super::native_hw::native_connect(s, addr);
    }
    net_init()?;
    let uc = to_uncached_addr(NET_BUF.get() as usize) as *mut CmdPkt;
    unsafe {
        write_volatile(
            uc,
            CmdPkt {
                socket: s,
                sockaddr: addr.to_raw(),
                len: 16,
            },
        );
    }
    if call_net(Ps2IpsFn::Connect, core::mem::size_of::<CmdPkt>(), 4)? < 0 {
        Err(NetError::ConnectFailed)
    } else {
        Ok(())
    }
}

pub fn ps2ips_bind(s: i32, addr: SocketAddrV4) -> Result<(), NetError> {
    if super::native_hw::is_native_active() {
        return super::native_hw::native_bind(s, addr);
    }
    net_init()?;
    let uc = to_uncached_addr(NET_BUF.get() as usize) as *mut CmdPkt;
    unsafe {
        write_volatile(
            uc,
            CmdPkt {
                socket: s,
                sockaddr: addr.to_raw(),
                len: 16,
            },
        );
    }
    if call_net(Ps2IpsFn::Bind, core::mem::size_of::<CmdPkt>(), 4)? < 0 {
        Err(NetError::IoFailed)
    } else {
        Ok(())
    }
}

pub fn ps2ips_listen(s: i32, backlog: i32) -> Result<(), NetError> {
    if super::native_hw::is_native_active() {
        return Err(NetError::IoFailed);
    }
    net_init()?;
    let uc = to_uncached_addr(NET_BUF.get() as usize) as *mut ListenPkt;
    unsafe { write_volatile(uc, ListenPkt { s, backlog }) };
    if call_net(Ps2IpsFn::Listen, core::mem::size_of::<ListenPkt>(), 4)? < 0 {
        Err(NetError::IoFailed)
    } else {
        Ok(())
    }
}

pub fn ps2ips_send(s: i32, data: &[u8]) -> Result<usize, NetError> {
    if data.is_empty() {
        return Ok(0);
    }
    if super::native_hw::is_native_active() {
        return super::native_hw::native_send(s, data);
    }
    net_init()?;

    // Fast path when RustedPS2's native `rps2-ips.irx` is active: single 4 KB aligned RPC, zero Rests/GetOtherData.
    let fast_max = ps2ips_fast_burst_limit();
    if fast_max > 0 {
        let n = data.len().min(fast_max);
        let fb_ptr = NET_FAST_BUF.get() as *mut u8;
        let fb_uc = to_uncached_addr(fb_ptr as usize) as *mut u8;
        let fb_phys = to_dma_phys_addr(fb_ptr as usize);
        let hdr = FastIoHdr {
            socket_or_res: s,
            len: n as i32,
            flags: 0,
            reserved: 0,
        };
        unsafe {
            write_volatile(fb_uc.cast::<FastIoHdr>(), hdr);
            core::ptr::copy_nonoverlapping(data.as_ptr(), fb_uc.add(FAST_HDR_SIZE), n);
        }
        let send_len = (FAST_HDR_SIZE + n + 15) & !15;
        let cd_uc = to_uncached_addr(NET_CD.get() as usize) as *const SifRpcClientData;
        flush_cache(CacheOp::WritebackDcache);
        sif_call_rpc(cd_uc, Ps2IpsFn::FastSend as i32, fb_phys, send_len, fb_phys, 4)
            .map_err(|_| NetError::IoFailed)?;
        let res = unsafe { read_volatile(fb_uc.cast::<i32>()) };
        return if res < 0 {
            Err(NetError::IoFailed)
        } else {
            Ok((res as usize).min(n))
        };
    }

    // Legacy fallback: cap to `PS2IPS_MAX_IO_CHUNK` (896 B) to prevent overflow on older bridges.
    let chunk = &data[..ps2ips_clamp_io_len(data.len())];
    let addr = chunk.as_ptr() as usize;
    let phys_addr = to_dma_phys_addr(addr);
    let mis = ((64 - (addr & 0x3F)) & 0x3F).min(chunk.len());
    let mut pkt = SendPkt {
        socket: s,
        length: chunk.len() as i32,
        flags: 0,
        // Matches `ps2ipc.c`: `ee_addr` is the original physical buffer address; IOP adds `malign` internally.
        ee_addr: phys_addr,
        sockaddr: SockAddrIn::default(),
        malign: mis as i32,
        malign_buff: [0; 64],
    };
    pkt.malign_buff[..mis].copy_from_slice(&chunk[..mis]);
    let uc = to_uncached_addr(NET_BUF.get() as usize) as *mut SendPkt;
    unsafe { write_volatile(uc, pkt) };
    let res = call_net(Ps2IpsFn::Send, core::mem::size_of::<SendPkt>(), 4)?;
    if res < 0 {
        Err(NetError::IoFailed)
    } else {
        Ok((res as usize).min(chunk.len()))
    }
}

pub fn ps2ips_recv(s: i32, dst: &mut [u8]) -> Result<usize, NetError> {
    if dst.is_empty() {
        return Ok(0);
    }
    if super::native_hw::is_native_active() {
        return super::native_hw::native_recv(s, dst);
    }
    net_init()?;

    // Fast path when RustedPS2's native `rps2-ips.irx` is active: single 4 KB aligned RPC, zero Rests/BUSERR.
    let fast_max = ps2ips_fast_burst_limit();
    if fast_max > 0 {
        let want = dst.len().min(fast_max);
        let fb_ptr = NET_FAST_BUF.get() as *mut u8;
        let fb_uc = to_uncached_addr(fb_ptr as usize) as *mut u8;
        let fb_phys = to_dma_phys_addr(fb_ptr as usize);
        let hdr = FastIoHdr {
            socket_or_res: s,
            len: want as i32,
            flags: 0,
            reserved: 0,
        };
        unsafe { write_volatile(fb_uc.cast::<FastIoHdr>(), hdr) };
        let recv_len = (FAST_HDR_SIZE + want + 15) & !15;
        let cd_uc = to_uncached_addr(NET_CD.get() as usize) as *const SifRpcClientData;
        flush_cache(CacheOp::WritebackDcache);
        sif_call_rpc(
            cd_uc,
            Ps2IpsFn::FastRecv as i32,
            fb_phys,
            FAST_HDR_SIZE,
            fb_phys,
            recv_len,
        )
        .map_err(|_| NetError::IoFailed)?;
        let out_hdr = unsafe { read_volatile(fb_uc.cast::<FastIoHdr>()) };
        if out_hdr.socket_or_res < 0 {
            return Err(NetError::IoFailed);
        }
        let got = (out_hdr.socket_or_res as usize).min(want);
        if got > 0 {
            unsafe {
                core::ptr::copy_nonoverlapping(fb_uc.add(FAST_HDR_SIZE), dst.as_mut_ptr(), got);
            }
        }
        return Ok(got);
    }

    let rests_uc = to_uncached_addr(NET_RESTS.get() as usize) as *mut RestsPkt;
    unsafe { write_volatile(rests_uc, RestsPkt::default()) };
    let chunk_len = ps2ips_clamp_io_len(dst.len()).min(1024);
    // Always DMA into a 64B-aligned static bounce buffer so unaligned stack/heap/Scratchpad
    // caller slices can never suffer EE cache-line writeback clobbering or Scratchpad DMA faults.
    let bounce_ptr = NET_LEGACY_RECV_BOUNCE.get() as *mut u8;
    let bounce_phys = to_dma_phys_addr(bounce_ptr as usize);
    let bounce_uc = to_uncached_addr(bounce_ptr as usize) as *mut u8;
    let uc = to_uncached_addr(NET_BUF.get() as usize) as *mut RecvPkt;
    unsafe {
        write_volatile(
            uc,
            RecvPkt {
                socket: s,
                length: chunk_len as i32,
                flags: 0,
                ee_addr: bounce_phys,
                intr_data: to_dma_phys_addr(NET_RESTS.get() as usize),
            },
        );
    }
    // `r_recv_pkt` is 20 bytes (`s32 ret` + `struct sockaddr[16]`), matching `ps2ipc.c`.
    let res = call_net(Ps2IpsFn::Recv, core::mem::size_of::<RecvPkt>(), 20)?;
    if res < 0 {
        return Err(NetError::IoFailed);
    }
    let received = (res as usize).min(chunk_len);
    if received > 0 {
        let r = unsafe { read_volatile(rests_uc) };
        let dma_start = bounce_phys as usize;
        let dma_end = dma_start.saturating_add(received);
        if r.ssize > 0 && r.sbuf != 0 {
            let d = to_dma_phys_addr(r.sbuf as usize) as usize;
            let n = (r.ssize as usize).min(r.sbuffer.len());
            if d >= dma_start && d.saturating_add(n) <= dma_end {
                let off = d - dma_start;
                for i in 0..n {
                    unsafe { write_volatile(bounce_uc.add(off + i), r.sbuffer[i]) };
                }
            }
        }
        if r.esize > 0 && r.ebuf != 0 {
            let d = to_dma_phys_addr(r.ebuf as usize) as usize;
            let n = (r.esize as usize).min(r.ebuffer.len());
            if d >= dma_start && d.saturating_add(n) <= dma_end {
                let off = d - dma_start;
                for i in 0..n {
                    unsafe { write_volatile(bounce_uc.add(off + i), r.ebuffer[i]) };
                }
            }
        }
        for (i, byte) in dst.iter_mut().take(received).enumerate() {
            *byte = unsafe { read_volatile(bounce_uc.add(i)) };
        }
    }
    Ok(received)
}

pub fn ps2ips_getconfig(netif: &str) -> Result<IpConfig, NetError> {
    if super::native_hw::is_native_active() {
        return super::native_hw::native_getconfig();
    }
    net_init()?;
    let mut name = [0u8; 8];
    let n = netif.len().min(7);
    name[..n].copy_from_slice(&netif.as_bytes()[..n]);
    let uc = to_uncached_addr(NET_BUF.get() as usize) as *mut [u8; 8];
    unsafe { write_volatile(uc, name) };
    let _ = call_net(Ps2IpsFn::GetConfig, 8, core::mem::size_of::<IpConfig>())?;
    let out_uc = to_uncached_addr(NET_BUF.get() as usize) as *const IpConfig;
    Ok(unsafe { read_volatile(out_uc) })
}

pub fn ps2ips_setconfig(cfg: &IpConfig) -> Result<(), NetError> {
    if super::native_hw::is_native_active() {
        return Err(NetError::IoFailed);
    }
    net_init()?;
    let uc = to_uncached_addr(NET_BUF.get() as usize) as *mut IpConfig;
    unsafe { write_volatile(uc, *cfg) };
    let _ = call_net(Ps2IpsFn::SetConfig, core::mem::size_of::<IpConfig>(), 4)?;
    Ok(())
}

/// Resolves an IPv4 hostname using `ps2ips` or the native `ps2-net` UDP DNS client.
pub fn ps2ips_gethostbyname(host: &str) -> Result<Ipv4Addr, NetError> {
    if super::native_hw::is_native_active() {
        return crate::dns::resolve_host(host);
    }
    net_init()?;
    let bytes = host.as_bytes();
    if bytes.is_empty() || bytes.len() >= 256 {
        return Err(NetError::InvalidAddress);
    }
    let mut name = [0u8; 256];
    name[..bytes.len()].copy_from_slice(bytes);
    let uc = to_uncached_addr(NET_BUF.get() as usize) as *mut [u8; 256];
    unsafe { write_volatile(uc, name) };
    let _ = call_net(
        Ps2IpsFn::GetHostByName,
        256,
        core::mem::size_of::<GetHostByNameResPkt>(),
    )?;
    let out_uc = to_uncached_addr(NET_BUF.get() as usize) as *const GetHostByNameResPkt;
    let res = unsafe { read_volatile(out_uc) };
    if res.result == 0 && res.h_length == 4 {
        Ok(Ipv4Addr(res.h_addr))
    } else {
        Err(NetError::ConnectFailed)
    }
}

pub fn ps2ips_disconnect(s: i32) {
    if super::native_hw::is_native_active() {
        super::native_hw::native_disconnect(s);
        return;
    }
    if net_init().is_ok() {
        let uc = to_uncached_addr(NET_BUF.get() as usize) as *mut i32;
        unsafe { write_volatile(uc, s) };
        let _ = call_net(Ps2IpsFn::Disconnect, 4, 4);
    }
}

/// Waits up to `timeout_ms` for socket `s` to become readable via `PS2IPS_ID_SELECT`.
/// Returns `Ok(true)` when data/EOF is ready, `Ok(false)` on timeout.
pub fn ps2ips_select_read(s: i32, timeout_ms: u32) -> Result<bool, NetError> {
    if super::native_hw::is_native_active() {
        return super::native_hw::native_select_read(s, timeout_ms);
    }
    if !(0..16).contains(&s) {
        return Err(NetError::InvalidAddress);
    }
    net_init()?;
    let mut pkt = SelectPkt {
        maxfdp1_or_result: s + 1,
        timeout_p: 1,
        timeout_sec: (timeout_ms / 1000) as i32,
        timeout_usec: ((timeout_ms % 1000) * 1000) as i32,
        readset_p: 1,
        writeset_p: 0,
        exceptset_p: 0,
        readset: [0; 2],
        writeset: [0; 2],
        exceptset: [0; 2],
        _pad: [0; 2],
    };
    pkt.readset[(s as usize) >> 3] = 1u8 << ((s as usize) & 7);
    let uc = to_uncached_addr(NET_BUF.get() as usize) as *mut SelectPkt;
    unsafe { write_volatile(uc, pkt) };
    let sz = core::mem::size_of::<SelectPkt>();
    let res = call_net(Ps2IpsFn::Select, sz, sz)?;
    if res < 0 {
        return Err(NetError::IoFailed);
    }
    if res == 0 {
        return Ok(false);
    }
    let out = unsafe { read_volatile(uc) };
    let ready = (out.readset[(s as usize) >> 3] & (1u8 << ((s as usize) & 7))) != 0;
    Ok(ready)
}

/// Reads the DHCP/configured DNS server IPv4 address at slot `idx` (`0` or `1`) from `ps2ips`.
pub fn ps2ips_dns_getserver(idx: u8) -> Result<Ipv4Addr, NetError> {
    if super::native_hw::is_native_active() {
        return super::native_hw::native_dns_getserver(idx);
    }
    if idx >= 2 {
        return Err(NetError::InvalidAddress);
    }
    net_init()?;
    let uc = to_uncached_addr(NET_BUF.get() as usize) as *mut u8;
    unsafe { write_volatile(uc, idx) };
    let _ = call_net(
        Ps2IpsFn::DnsGetServer,
        1,
        core::mem::size_of::<DnsGetServerResPkt>(),
    )?;
    let out_uc = to_uncached_addr(NET_BUF.get() as usize) as *const DnsGetServerResPkt;
    let res = unsafe { read_volatile(out_uc) };
    Ok(Ipv4Addr(res.dns_server))
}

/// Loads bundled PS2 network IRX modules (`ps2dev9`, `netman`, `smap`, `ps2ip-nm`, `ps2ips`),
/// binds `PS2IPS`, and initiates DHCP on `sm0` **without blocking** for lease completion.
pub fn start_net_irx_dhcp(bundle: &NetIrxBundle<'_>) -> Result<IpConfig, NetError> {
    if let (Some(dev9), Some(smap)) = (bundle.rps2_dev9, bundle.rps2_smap) {
        return super::native_hw::start_native_stack(dev9, smap);
    }
    let slots = [
        bundle.ps2dev9,
        bundle.netman,
        bundle.smap,
        bundle.ps2ip,
        bundle.ps2ips,
    ];
    for irx in slots.into_iter().flatten() {
        let _ = crate::iop::hw::load_module_buffer(irx, "");
    }
    net_init()?;

    let cur = ps2ips_getconfig("sm0").unwrap_or_else(|_| IpConfig::dhcp_sm0());
    if cur.dhcp_enabled == 0 {
        let mut req = cur;
        if req.netif_name[0] == 0 {
            req.netif_name = *b"sm0\0";
        }
        req.ip = [0; 4];
        req.netmask = [0; 4];
        req.gw = [0; 4];
        req.dhcp_enabled = 1;
        let _ = ps2ips_setconfig(&req);
    }
    ps2ips_getconfig("sm0")
}

/// Waits up to `timeout_ms` using hardware EE `Timer1` (`576 ticks/ms`) for `sm0` to finish DHCP.
pub fn wait_for_dhcp(timeout_ms: u32) -> Result<IpConfig, NetError> {
    if super::native_hw::is_native_active() {
        return super::native_hw::wait_native_dhcp(timeout_ms);
    }
    use ps2_hal::timer::{init_channel_free_running, read_channel_counter16, TimerChannel, TimerClock};

    net_init()?;
    let mut last = ps2ips_getconfig("sm0")?;
    if last.is_ready() {
        return Ok(last);
    }

    init_channel_free_running(TimerChannel::Timer1, TimerClock::BusClkDiv256);
    let mut prev = read_channel_counter16(TimerChannel::Timer1);
    let mut elapsed_ticks: u64 = 0;
    let target_ticks: u64 = (timeout_ms as u64) * 576;

    while elapsed_ticks < target_ticks {
        let now = read_channel_counter16(TimerChannel::Timer1);
        elapsed_ticks += now.wrapping_sub(prev) as u64;
        prev = now;

        // Poll IOP every ~40 ms without saturating SIFRPC.
        if let Ok(cfg) = ps2ips_getconfig("sm0") {
            last = cfg;
            if cfg.is_ready() {
                return Ok(cfg);
            }
        }
        let step_target = elapsed_ticks + (40 * 576);
        while elapsed_ticks < step_target && elapsed_ticks < target_ticks {
            spin_nops();
            let t = read_channel_counter16(TimerChannel::Timer1);
            elapsed_ticks += t.wrapping_sub(prev) as u64;
            prev = t;
        }
    }
    Ok(last)
}

/// Loads bundled PS2 network IRX modules (`ps2dev9`, `netman`, `smap`, `ps2ip-nm`, `ps2ips`),
/// binds `PS2IPS`, starts DHCP on `sm0`, and waits up to `4.5s` for an IPv4 lease.
pub fn load_net_irx_and_init(bundle: &NetIrxBundle<'_>) -> Result<IpConfig, NetError> {
    let cfg = start_net_irx_dhcp(bundle)?;
    if cfg.is_ready() {
        return Ok(cfg);
    }
    wait_for_dhcp(4500)
}
