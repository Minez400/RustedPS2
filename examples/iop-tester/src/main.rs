#![no_std]
#![no_main]

//! Live hardware/PCSX2 verification app for RustedPS2's pure-Rust IRX ecosystem:
//! 1. `rps2-core.irx`: live IOP RAM & 64-bit SysClock telemetry + 4,064 B FNV-1a SIF burst echo.
//! 2. `rps2-dev9.irx`: SPEED ASIC probe, IRQ 13 multiplexer, and 93C46 EEPROM MAC reader.
//! 3. `rps2-smap.irx`: pure-Rust SMAP/EMAC3/PHY Ethernet driver + DHCP Discover/Offer roundtrip.
//! 4. `rps2-ata.irx`: pure-Rust DEV9/ATA-6 HDD driver (`IDENTIFY DEVICE`, LBA28/LBA48 sectors).
//! 5. `rps2-usb.irx`: pure-Rust OHCI 1.0a USB 1.1 Host Controller driver (root hub & IRQ 22).
//! 6. `rps2-audio.irx`: pure-Rust SPU2 Core 1 looped AutoDMA `AUDSRV` PCM streaming driver.

use ps2::prelude::*;
use ps2::raw::io::ata_bridge::{ata_flags, model_str, AtaIdentifyReply};
#[cfg(target_arch = "mips")]
use ps2::raw::io::ata_bridge::hw::{bind_ata_bridge, identify_ata};
use ps2::raw::io::iop_bridge::{CoreInfoReply, CORE_BRIDGE_MAX_PAYLOAD};
#[cfg(target_arch = "mips")]
use ps2::raw::io::iop_bridge::hw::{bind_core_bridge, echo_burst, query_core_info};
use ps2::raw::io::smap_bridge::{
    build_dhcp_discover_frame, parse_dhcp_offer_ip, smap_link, SmapInfoReply,
};
#[cfg(target_arch = "mips")]
use ps2::raw::io::smap_bridge::hw::{
    bind_smap_bridge, query_smap_info, rx_raw_batch, tx_raw_frame,
};
use ps2::raw::io::usb_bridge::UsbInfoReply;
#[cfg(target_arch = "mips")]
use ps2::raw::io::usb_bridge::hw::{bind_usb_bridge, query_usb_info};
#[cfg(target_arch = "mips")]
use ps2::system::System;

#[repr(C, align(16))]
struct AlignedIrx<const N: usize>([u8; N]);

static RPS2_CORE_IRX: AlignedIrx<{ include_bytes!("../../../toolchains/irx/native/rps2-core.irx").len() }> =
    AlignedIrx(*include_bytes!("../../../toolchains/irx/native/rps2-core.irx"));
static RPS2_DEV9_IRX: AlignedIrx<{ include_bytes!("../../../toolchains/irx/native/rps2-dev9.irx").len() }> =
    AlignedIrx(*include_bytes!("../../../toolchains/irx/native/rps2-dev9.irx"));
static RPS2_SMAP_IRX: AlignedIrx<{ include_bytes!("../../../toolchains/irx/native/rps2-smap.irx").len() }> =
    AlignedIrx(*include_bytes!("../../../toolchains/irx/native/rps2-smap.irx"));
static RPS2_ATA_IRX: AlignedIrx<{ include_bytes!("../../../toolchains/irx/native/rps2-ata.irx").len() }> =
    AlignedIrx(*include_bytes!("../../../toolchains/irx/native/rps2-ata.irx"));
static RPS2_USB_IRX: AlignedIrx<{ include_bytes!("../../../toolchains/irx/native/rps2-usb.irx").len() }> =
    AlignedIrx(*include_bytes!("../../../toolchains/irx/native/rps2-usb.irx"));
static RPS2_AUDIO_IRX: AlignedIrx<{ include_bytes!("../../../toolchains/irx/native/rps2-audio.irx").len() }> =
    AlignedIrx(*include_bytes!("../../../toolchains/irx/native/rps2-audio.irx"));

static BURST_PAYLOAD: StaticCell<[u8; CORE_BRIDGE_MAX_PAYLOAD]> =
    StaticCell::new([0u8; CORE_BRIDGE_MAX_PAYLOAD]);

const DHCP_XID: u32 = 0x5250_5332;

#[derive(Clone, Copy)]
struct TestState {
    core_mod_id: Result<i32, i32>,
    dev9_mod_id: Result<i32, i32>,
    smap_mod_id: Result<i32, i32>,
    ata_mod_id: Result<i32, i32>,
    usb_mod_id: Result<i32, i32>,
    audio_mod_id: Result<i32, i32>,
    core_bound: bool,
    smap_bound: bool,
    ata_bound: bool,
    usb_bound: bool,
    audio_ready: bool,
    core_info: Option<CoreInfoReply>,
    smap_info: Option<SmapInfoReply>,
    ata_info: Option<AtaIdentifyReply>,
    usb_info: Option<UsbInfoReply>,
    burst_seq: u32,
    burst_pass: u32,
    burst_fail: u32,
    last_burst_ok: Option<bool>,
    dhcp_sent: u32,
    dhcp_auto_fired: bool,
    dhcp_offer_ip: Option<[u8; 4]>,
    rx_frames_ee: u32,
}

fn fill_pattern(buf: &mut [u8], seed: u32) {
    let mut x = seed.wrapping_mul(0x9E37_79B9) ^ 0xA5A5_5A5A;
    for b in buf.iter_mut() {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *b = (x >> 24) as u8;
    }
}

fn run_burst(st: &mut TestState) {
    st.burst_seq = st.burst_seq.wrapping_add(1);
    let ok = BURST_PAYLOAD.with(|payload| {
        fill_pattern(payload, st.burst_seq);
        #[cfg(target_arch = "mips")]
        let res = echo_burst(st.burst_seq, payload).unwrap_or(false);
        #[cfg(not(target_arch = "mips"))]
        let res = false;
        res
    });
    st.last_burst_ok = Some(ok);
    if ok {
        st.burst_pass += 1;
    } else {
        st.burst_fail += 1;
    }
}

fn send_dhcp_discover(st: &mut TestState) {
    let Some(info) = st.smap_info else { return };
    let mut frame = [0u8; 360];
    let Some(len) = build_dhcp_discover_frame(info.mac, DHCP_XID, &mut frame) else { return };
    st.dhcp_sent = st.dhcp_sent.wrapping_add(1);
    #[cfg(target_arch = "mips")]
    {
        let _ = tx_raw_frame(st.dhcp_sent, &frame[..len]);
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = len;
    }
}

fn poll_smap_rx(st: &mut TestState) {
    #[cfg(target_arch = "mips")]
    {
        let _ = rx_raw_batch(|frame| {
            st.rx_frames_ee = st.rx_frames_ee.wrapping_add(1);
            if let Some(ip) = parse_dhcp_offer_ip(frame, DHCP_XID) {
                st.dhcp_offer_ip = Some(ip);
            }
        });
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (st, parse_dhcp_offer_ip(&[], DHCP_XID));
    }
}

#[cfg(target_arch = "mips")]
fn load_irx(buf: &[u8]) -> Result<i32, i32> {
    System::load_irx_buffer(buf, "").map_err(|_| -1)
}

#[cfg(not(target_arch = "mips"))]
fn load_irx(_buf: &[u8]) -> Result<i32, i32> {
    Err(-1)
}

#[ps2::main(resolution = "640x448p", boot_logo = false)]
fn main() {
    Debug::toggle_on(Btn::Select);

    let core_res = load_irx(&RPS2_CORE_IRX.0);
    let dev9_res = load_irx(&RPS2_DEV9_IRX.0);
    let smap_res = if dev9_res.is_ok() { load_irx(&RPS2_SMAP_IRX.0) } else { Err(-2) };
    let ata_res = if dev9_res.is_ok() { load_irx(&RPS2_ATA_IRX.0) } else { Err(-2) };
    let usb_res = load_irx(&RPS2_USB_IRX.0);
    #[cfg(target_arch = "mips")]
    let _ = System::load_irx("rom0:LIBSD", "");
    let audio_res = load_irx(&RPS2_AUDIO_IRX.0);

    let (mut core_bound, mut smap_bound, mut ata_bound, mut usb_bound, mut audio_ready) =
        (false, false, false, false, false);

    #[cfg(target_arch = "mips")]
    {
        for _ in 0..32 {
            if core_res.is_ok() && !core_bound {
                core_bound = bind_core_bridge().unwrap_or(false);
            }
            if smap_res.is_ok() && !smap_bound {
                smap_bound = bind_smap_bridge().unwrap_or(false);
            }
            if ata_res.is_ok() && !ata_bound {
                ata_bound = bind_ata_bridge().unwrap_or(false);
            }
            if usb_res.is_ok() && !usb_bound {
                usb_bound = bind_usb_bridge().unwrap_or(false);
            }
            if (core_res.is_err() || core_bound)
                && (smap_res.is_err() || smap_bound)
                && (ata_res.is_err() || ata_bound)
                && (usb_res.is_err() || usb_bound)
            {
                break;
            }
        }
        if audio_res.is_ok() {
            audio_ready = ps2::sound::Sound::init().is_ok();
        }
    }

    let mut st = TestState {
        core_mod_id: core_res,
        dev9_mod_id: dev9_res,
        smap_mod_id: smap_res,
        ata_mod_id: ata_res,
        usb_mod_id: usb_res,
        audio_mod_id: audio_res,
        core_bound,
        smap_bound,
        ata_bound,
        usb_bound,
        audio_ready,
        core_info: None,
        smap_info: None,
        ata_info: None,
        usb_info: None,
        burst_seq: 0,
        burst_pass: 0,
        burst_fail: 0,
        last_burst_ok: None,
        dhcp_sent: 0,
        dhcp_auto_fired: false,
        dhcp_offer_ip: None,
        rx_frames_ee: 0,
    };

    if st.core_bound {
        run_burst(&mut st);
    }
    #[cfg(target_arch = "mips")]
    if st.ata_bound {
        st.ata_info = identify_ata(0).ok();
    }

    while next_frame() {
        set_clear_color(rgb(12, 18, 30));

        #[cfg(target_arch = "mips")]
        {
            if st.core_bound {
                if let Ok(rep) = query_core_info() {
                    st.core_info = Some(rep);
                }
                if pad(0).just_pressed(Btn::Cross) {
                    run_burst(&mut st);
                }
            }
            if st.smap_bound {
                if let Ok(info) = query_smap_info() {
                    st.smap_info = Some(info);
                    if info.link_up() && !st.dhcp_auto_fired {
                        st.dhcp_auto_fired = true;
                        send_dhcp_discover(&mut st);
                    }
                }
                if pad(0).just_pressed(Btn::Circle) {
                    send_dhcp_discover(&mut st);
                }
                poll_smap_rx(&mut st);
            }
            if st.ata_bound && pad(0).just_pressed(Btn::Triangle) {
                st.ata_info = identify_ata(0).ok();
            }
            if st.usb_bound {
                if let Ok(info) = query_usb_info() {
                    st.usb_info = Some(info);
                }
            }
        }

        render_dashboard(&st);
    }
}

fn mod_tag(res: Result<i32, i32>, bound: bool) -> (Rgba32, &'static str) {
    match (res, bound) {
        (Ok(_), true) => (GREEN, "OK "),
        (Ok(_), false) => (YELLOW, "LD "),
        (Err(_), _) => (RED, "NO "),
    }
}

fn render_dashboard(st: &TestState) {
    draw_panel(14.0, 10.0, 612.0, 32.0, rgb(22, 34, 58), CYAN);
    text_center!(320, 18, YELLOW, "RUSTEDPS2 PURE-RUST IRX SUITE (6 NATIVE DRIVERS)");

    // Compact 2-column native IRX module status bar
    let (c0, t0) = mod_tag(st.core_mod_id, st.core_bound);
    let (c1, t1) = mod_tag(st.dev9_mod_id, st.dev9_mod_id.is_ok());
    let (c2, t2) = mod_tag(st.smap_mod_id, st.smap_bound);
    let (c3, t3) = mod_tag(st.ata_mod_id, st.ata_bound);
    let (c4, t4) = mod_tag(st.usb_mod_id, st.usb_bound);
    let (c5, t5) = mod_tag(st.audio_mod_id, st.audio_ready);
    text!(20, 48, c0, "[{}] rps2-core  ({}B)", t0, RPS2_CORE_IRX.0.len());
    text!(224, 48, c1, "[{}] rps2-dev9  ({}B)", t1, RPS2_DEV9_IRX.0.len());
    text!(428, 48, c2, "[{}] rps2-smap  ({}B)", t2, RPS2_SMAP_IRX.0.len());
    text!(20, 66, c3, "[{}] rps2-ata   ({}B)", t3, RPS2_ATA_IRX.0.len());
    text!(224, 66, c4, "[{}] rps2-usb   ({}B)", t4, RPS2_USB_IRX.0.len());
    text!(428, 66, c5, "[{}] rps2-audio ({}B)", t5, RPS2_AUDIO_IRX.0.len());

    // Core IOP telemetry
    draw_panel(14.0, 88.0, 612.0, 66.0, rgb(18, 26, 44), rgb(64, 96, 148));
    if let Some(info) = st.core_info {
        let clk = ((info.sys_clock_hi as u64) << 32) | (info.sys_clock_lo as u64);
        text!(24, 96, CYAN, "IOP CORE: RAM {}KB | Free {}KB | MaxBlk {}KB | Clk 0x{:010X}",
            info.total_iop_ram / 1024, info.free_iop_ram / 1024, info.max_free_block / 1024, clk);
    } else {
        text!(24, 96, GRAY, "IOP CORE: waiting for rps2-core.irx...");
    }
    let bcol = match st.last_burst_ok { Some(true) => GREEN, Some(false) => RED, None => GRAY };
    text!(24, 120, bcol, "4064B SIF BURST (FNV-1a): PASS={} FAIL={} (seq #{})",
        st.burst_pass, st.burst_fail, st.burst_seq);

    // Native Ethernet (rps2-dev9 + rps2-smap)
    draw_panel(14.0, 162.0, 612.0, 114.0, rgb(18, 28, 42), rgb(64, 156, 124));
    text!(24, 170, CYAN, "NATIVE ETHERNET (rps2-dev9 + rps2-smap):");
    if let Some(si) = st.smap_info {
        let m = si.mac;
        let eep = if (si.link_flags & smap_link::MAC_EEPROM_OK) != 0 { "EEPROM" } else { "FALLBACK" };
        let link = if si.link_up() { "UP" } else { "NEGOTIATING" };
        text!(24, 192, WHITE, "MAC {:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X} ({}) | LINK {} | IRQ13={}",
            m[0], m[1], m[2], m[3], m[4], m[5], eep, link, si.irq_count);
        text!(24, 214, WHITE, "TX={} RX={} DROPS={} TX_FREE={}/64 EE_RX={}",
            si.tx_frames, si.rx_frames, si.rx_drops, si.tx_ring_free, st.rx_frames_ee);
        if let Some(ip) = st.dhcp_offer_ip {
            text!(24, 236, GREEN, "DHCP OFFER IP={}.{}.{}.{} (sent={})",
                ip[0], ip[1], ip[2], ip[3], st.dhcp_sent);
        } else {
            text!(24, 236, YELLOW, "DHCP DISCOVER sent={} | waiting...", st.dhcp_sent);
        }
    } else {
        text!(24, 194, GRAY, "Waiting for rps2-smap.irx...");
    }

    // Native Storage (rps2-ata) & USB OHCI (rps2-usb)
    draw_panel(14.0, 284.0, 612.0, 116.0, rgb(20, 24, 40), rgb(148, 112, 64));
    if let Some(ata) = st.ata_info {
        if (ata.flags & ata_flags::PRESENT) != 0 {
            let mb = ata.total_sectors / 2048;
            let lba = if (ata.flags & ata_flags::LBA48) != 0 { "LBA48" } else { "LBA28" };
            text!(24, 294, GREEN, "ATA HDD (rps2-ata): {} ({} MB, {})", model_str(&ata), mb, lba);
        } else {
            text!(24, 294, YELLOW, "ATA (rps2-ata): sem HDD | raw=0x{:04X} err=0x{:02X} stage={} rev=0x{:02X} [TRI]=re-probe",
                ata.raw_status, ata.ata_error, ata.probe_stage, ata.speed_rev);
        }
    } else {
        text!(24, 294, GRAY, "ATA HDD (rps2-ata): not bound / ATA absent");
    }

    if let Some(usb) = st.usb_info {
        text!(24, 326, CYAN, "USB OHCI (rps2-usb): rev=0x{:02X} ports={} irq22={} xfers={}",
            usb.hc_revision & 0xFF, usb.num_ports, usb.irq_count, usb.xfer_count);
        text!(24, 348, WHITE, "Port0=0x{:08X} ({})  Port1=0x{:08X} ({})",
            usb.port_status[0],
            if (usb.port_status[0] & 1) != 0 { "CONN" } else { "EMPTY" },
            usb.port_status[1],
            if (usb.port_status[1] & 1) != 0 { "CONN" } else { "EMPTY" });
    } else {
        text!(24, 326, GRAY, "USB OHCI (rps2-usb): waiting...");
    }

    text!(24, 374, if st.audio_ready { GREEN } else { YELLOW },
        "SPU2 AUDIO (rps2-audio): {}", if st.audio_ready { "READY (AutoDMA 48kHz)" } else { "UNAVAILABLE" });

    text!(18, 414, WHITE, "[X] Burst 4KB | [O] DHCP | [SELECT] Debug | FPS: {:.1}", fps());
}
