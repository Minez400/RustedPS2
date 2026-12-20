//! Pure-Rust PlayStation 2 EE networking backend powered by `ps2-net` + `rps2-dev9.irx` + `rps2-smap.irx`.
//!
//! Runs Ethernet, ARP, IPv4, ICMP, DHCP, UDP, and sliding-window TCP at 294 MHz on the Emotion Engine
//! while the IOP executes only 11.6 KB of native pure-Rust MMIO/IRQ/SIF drivers.
//! Zero `unsafe` in this module — all state is synchronized via `ps2_hal::critical`.

use ps2_hal::critical::{CriticalBorrowCell, CriticalCell};
use ps2_hal::syscall::spin_nops;
use ps2_hal::timer::{init_channel_free_running, read_channel_counter16, TimerChannel, TimerClock};
use ps2_net::{FrameDevice, NetStack, StackError, StackSocketKind};

use crate::net::{IpConfig, Ipv4Addr, NetError, SocketAddrV4, SocketKind};
use crate::sif_rpc::hw::{iop_reboot_count, sif_init_rpc};
use crate::smap_bridge::hw::{bind_smap_bridge, query_smap_info, rx_raw_batch, tx_raw_frame};

const TIMER1_TICKS_PER_MS: u64 = 576;

struct MonotonicClock {
    initialized: bool,
    last_raw: u16,
    total_ticks: u64,
}

impl MonotonicClock {
    const fn new() -> Self {
        Self {
            initialized: false,
            last_raw: 0,
            total_ticks: 0,
        }
    }

    fn now_ms(&mut self) -> u64 {
        if !self.initialized {
            init_channel_free_running(TimerChannel::Timer1, TimerClock::BusClkDiv256);
            self.last_raw = read_channel_counter16(TimerChannel::Timer1);
            self.initialized = true;
            return 0;
        }
        let cur = read_channel_counter16(TimerChannel::Timer1);
        self.total_ticks = self
            .total_ticks
            .wrapping_add(u64::from(cur.wrapping_sub(self.last_raw)));
        self.last_raw = cur;
        self.total_ticks / TIMER1_TICKS_PER_MS
    }
}

struct SmapFrameDevice {
    mac: [u8; 6],
    link_up_cached: bool,
    link_poll_counter: u16,
    tx_seq: u32,
    last_rx_got: usize,
}

impl SmapFrameDevice {
    const fn new() -> Self {
        Self {
            mac: [0; 6],
            link_up_cached: false,
            link_poll_counter: 0,
            tx_seq: 0,
            last_rx_got: 0,
        }
    }

    fn refresh_info(&mut self) -> bool {
        if let Ok(info) = query_smap_info() {
            self.mac = info.mac;
            self.link_up_cached = info.link_up();
            self.link_poll_counter = 0;
            return true;
        }
        false
    }
}

impl FrameDevice for SmapFrameDevice {
    fn mac_addr(&self) -> [u8; 6] {
        self.mac
    }

    fn link_up(&mut self) -> bool {
        // Re-check PHY link periodically even after coming up so cable disconnects are observed.
        self.link_poll_counter = self.link_poll_counter.wrapping_add(1);
        if !self.link_up_cached || (self.link_poll_counter & 0x3F) == 0 {
            let _ = self.refresh_info();
        }
        self.link_up_cached
    }

    fn tx_frame(&mut self, frame: &[u8]) -> bool {
        self.tx_seq = self.tx_seq.wrapping_add(1);
        match tx_raw_frame(self.tx_seq, frame) {
            Ok(rep) => rep.status == 0,
            Err(_) => false,
        }
    }

    fn rx_frames<F: FnMut(&[u8])>(&mut self, mut on_frame: F) {
        self.last_rx_got = 0;
        // Drain up to 3 batches (12 frames <= ~17.5 KB) per poll pass so bursts stay well inside
        // the 32 KB TCP RX sliding window and ACK promptly before the next burst arrives.
        for _ in 0..3 {
            let Ok(hdr) = rx_raw_batch(|frame| {
                self.last_rx_got += 1;
                on_frame(frame);
            }) else {
                break;
            };
            if hdr.remaining_queued == 0 || hdr.frame_count == 0 {
                break;
            }
        }
    }
}

struct NativeNetState {
    stack: NetStack,
    dev: SmapFrameDevice,
}

static NATIVE_EPOCH: CriticalCell<u32> = CriticalCell::new(u32::MAX);
static NATIVE_CLK: CriticalCell<MonotonicClock> = CriticalCell::new(MonotonicClock::new());
static NATIVE_NET: CriticalBorrowCell<NativeNetState> = CriticalBorrowCell::new(NativeNetState {
    stack: NetStack::new(),
    dev: SmapFrameDevice::new(),
});

#[inline]
fn map_err(e: StackError) -> NetError {
    match e {
        StackError::NotReady => NetError::NotInitialized,
        StackError::NoFreeSockets => NetError::SocketFailed,
        StackError::InvalidHandle => NetError::InvalidAddress,
        StackError::ConnectFailed => NetError::ConnectFailed,
        StackError::Timeout => NetError::Timeout,
        StackError::IoFailed => NetError::IoFailed,
    }
}

#[inline]
fn now_ms() -> u64 {
    NATIVE_CLK.with(MonotonicClock::now_ms)
}

/// Returns `true` when RustedPS2's native EE `ps2-net` + `rps2-smap.irx` stack is active.
pub fn is_native_active() -> bool {
    NATIVE_EPOCH.get() == iop_reboot_count()
}

fn current_ip_config(stack: &NetStack, dev: &SmapFrameDevice) -> IpConfig {
    let lease = stack.lease();
    let mut hw_addr = [0u8; 8];
    hw_addr[..6].copy_from_slice(&dev.mac);
    IpConfig {
        netif_name: *b"sm0\0",
        ip: lease.ip,
        netmask: lease.netmask,
        gw: lease.gateway,
        dhcp_enabled: 1,
        dhcp_status: if stack.is_bound() {
            IpConfig::DHCP_STATE_BOUND
        } else {
            1
        },
        hw_addr,
    }
}

/// Loads `rps2-dev9.irx` and `rps2-smap.irx`, binds `0x5250_0002`, and kicks off DHCPv4.
pub fn start_native_stack(dev9_irx: &[u8], smap_irx: &[u8]) -> Result<IpConfig, NetError> {
    if is_native_active() {
        return native_getconfig();
    }

    let _ = crate::iop::hw::load_module_buffer(dev9_irx, "");
    let _ = crate::iop::hw::load_module_buffer(smap_irx, "");

    sif_init_rpc().map_err(|_| NetError::BindFailed)?;
    let mut bound = false;
    for _ in 0..8192 {
        if let Ok(true) = bind_smap_bridge() {
            bound = true;
            break;
        }
        spin_nops();
    }
    if !bound {
        return Err(NetError::BindFailed);
    }

    NATIVE_NET.with(|st| {
        st.dev = SmapFrameDevice::new();
        st.stack.reset();
        let _ = st.dev.refresh_info();

        NATIVE_EPOCH.set(iop_reboot_count());

        let t0 = now_ms();
        st.stack.start_dhcp(&mut st.dev, t0);
        // Give fast virtual/LAN DHCP servers a brief non-blocking turn (~15 ms) to reply right away.
        for _ in 0..3 {
            let t = now_ms();
            st.stack.poll(&mut st.dev, t);
            if st.stack.is_bound() {
                break;
            }
            for _ in 0..400 {
                spin_nops();
            }
        }
        Ok(current_ip_config(&st.stack, &st.dev))
    })
}

pub fn native_getconfig() -> Result<IpConfig, NetError> {
    if !is_native_active() {
        return Err(NetError::NotInitialized);
    }
    NATIVE_NET.with(|st| {
        for _ in 0..2 {
            let t = now_ms();
            st.stack.poll(&mut st.dev, t);
            if st.stack.is_bound() {
                break;
            }
        }
        Ok(current_ip_config(&st.stack, &st.dev))
    })
}

pub fn wait_native_dhcp(timeout_ms: u32) -> Result<IpConfig, NetError> {
    if !is_native_active() {
        return Err(NetError::NotInitialized);
    }
    NATIVE_NET.with(|st| {
        let start = now_ms();
        loop {
            let t = now_ms();
            st.stack.poll(&mut st.dev, t);
            if st.stack.is_bound() || t.saturating_sub(start) >= u64::from(timeout_ms) {
                return Ok(current_ip_config(&st.stack, &st.dev));
            }
            for _ in 0..256 {
                spin_nops();
            }
        }
    })
}

pub fn native_dns_getserver(idx: u8) -> Result<Ipv4Addr, NetError> {
    if !is_native_active() || idx >= 2 {
        return Err(NetError::InvalidAddress);
    }
    NATIVE_NET.with(|st| Ok(Ipv4Addr(st.stack.lease().dns[usize::from(idx)])))
}

pub fn native_socket(kind: SocketKind) -> Result<i32, NetError> {
    if !is_native_active() {
        return Err(NetError::NotInitialized);
    }
    NATIVE_NET.with(|st| {
        let sk = match kind {
            SocketKind::TcpStream => StackSocketKind::Tcp,
            SocketKind::UdpDatagram => StackSocketKind::Udp,
        };
        st.stack.open_socket(sk).map_err(map_err)
    })
}

pub fn native_bind(fd: i32, addr: SocketAddrV4) -> Result<(), NetError> {
    if !is_native_active() {
        return Err(NetError::NotInitialized);
    }
    NATIVE_NET.with(|st| st.stack.bind_socket(fd, addr.port).map_err(map_err))
}

pub fn native_connect(fd: i32, addr: SocketAddrV4) -> Result<(), NetError> {
    if !is_native_active() {
        return Err(NetError::NotInitialized);
    }
    NATIVE_NET.with(|st| {
        st.stack
            .connect_socket(&mut st.dev, fd, addr.ip.0, addr.port, 6000, &mut || {
                spin_nops();
                now_ms()
            })
            .map_err(map_err)
    })
}

pub fn native_send(fd: i32, data: &[u8]) -> Result<usize, NetError> {
    if !is_native_active() {
        return Err(NetError::NotInitialized);
    }
    NATIVE_NET.with(|st| {
        st.stack
            .send_socket(&mut st.dev, fd, data, 5000, &mut || {
                spin_nops();
                now_ms()
            })
            .map_err(map_err)
    })
}

pub fn native_recv(fd: i32, dst: &mut [u8]) -> Result<usize, NetError> {
    if !is_native_active() {
        return Err(NetError::NotInitialized);
    }
    NATIVE_NET.with(|st| {
        st.stack
            .recv_socket(&mut st.dev, fd, dst, now_ms())
            .map_err(map_err)
    })
}

pub fn native_select_read(fd: i32, timeout_ms: u32) -> Result<bool, NetError> {
    if !is_native_active() {
        return Err(NetError::NotInitialized);
    }
    NATIVE_NET.with(|st| {
        st.stack
            .select_read(&mut st.dev, fd, u64::from(timeout_ms), &mut || {
                spin_nops();
                now_ms()
            })
            .map_err(map_err)
    })
}

pub fn native_disconnect(fd: i32) {
    if !is_native_active() {
        return;
    }
    NATIVE_NET.with(|st| {
        st.stack.close_socket(&mut st.dev, fd, &mut || {
            spin_nops();
            now_ms()
        });
    });
}
