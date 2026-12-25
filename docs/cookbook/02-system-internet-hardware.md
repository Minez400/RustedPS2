# RustedPS2 Cookbook — Part 2: System, Internet & Advanced Hardware (Levels 5–7)

> **Previous part ←** **[Part 1: From Hello World to Full 3D (Levels 1–4)](01-basics-to-3d.md)**

---

## Level 5 — Storage: 3D Memory Card Icon, USB, HDD & RTC

Shows how to save progress to **Memory Card (`mc0:`)** with `icon.sys` + an official OSDSYS 3D cube, mount **USB (`mass:`)** and **internal HDD (`hdd0:`/`pfs0:`)**, and read the console's **RTC clock**.

```rust
#![no_std]
#![no_main]

use core::cell::UnsafeCell;
use ps2::fs::{Fs, HddIrxBundle, OpenFlags, UsbIrxBundle, VfsReadSeek};
use ps2::mc::{write_cube_icon, McIconSys, McPort};
use ps2::prelude::*;
use ps2::system::System;

// Embed optional IRX drivers at compile time (no build.rs needed)
static USB_IRX: UsbIrxBundle<'static> = embed_usb_irx!("irx");
static HDD_IRX: HddIrxBundle<'static> = embed_hdd_irx!("irx");

// Static buffer (36 KB) for generating the 3D icon without overflowing the EE stack
struct StaticBuf(UnsafeCell<[u8; 36 * 1024]>);
unsafe impl Sync for StaticBuf {}
static ICO_BUF: StaticBuf = StaticBuf(UnsafeCell::new([0u8; 36 * 1024]));

#[ps2::main]
fn main() {
    let mc = McPort::SLOT0;
    let mc_ok = mc.init().is_ok();
    let usb_status = Fs::mount_mass_with(&USB_IRX);
    let hdd_status = Fs::mount_hdd_with(&HDD_IRX);
    let mut saved_msg = "Press [X] to save to mc0:";

    while next_frame() {
        set_clear_color(rgb(18, 22, 32));

        if mc_ok && pad(0).just_pressed(Btn::Cross) {
            let icon_sys = McIconSys::new("RUSTEDPS2\nSAVE SLOT 1", "icon.ico");
            let buf = unsafe { &mut *ICO_BUF.0.get() };
            if let Ok(ico_len) = write_cube_icon([64, 190, 255, 255], None, buf) {
                let _ = mc.write_save_icon("/BASCUS-99999RUST", &icon_sys, &buf[..ico_len]);
                let flags = OpenFlags::WRONLY.or(OpenFlags::CREAT).or(OpenFlags::TRUNC);
                if let Ok(mut f) = mc.open("/BASCUS-99999RUST/save.dat", flags) {
                    if f.write_all(b"PHASE=3;COINS=120").is_ok() {
                        saved_msg = "Saved with 3D icon to mc0:/BASCUS-99999RUST!";
                    }
                }
            }
        }

        // Quick read from a USB drive (`mass:/hello.txt`)
        if pad(0).just_pressed(Btn::Triangle) {
            #[cfg(target_arch = "mips")]
            if let Ok(mut f) = Fs::open("mass:/hello.txt", OpenFlags::RDONLY) {
                let mut tmp = [0u8; 64];
                let _ = f.read(&mut tmp);
                saved_msg = "Read mass:/hello.txt successfully!";
            }
        }

        if let Some(dt_now) = System::clock() {
            text!(24, 24, CYAN, "RTC: {:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                dt_now.year, dt_now.month, dt_now.day, dt_now.hour, dt_now.minute, dt_now.second);
        }
        text!(24, 56, WHITE, "MC0: {} | USB: {:?} | HDD: {:?}", mc_ok, usb_status, hdd_status);
        text!(24, 92, YELLOW, "{}", saved_msg);
        text!(24, 130, GRAY, "START+SELECT: Exit to PS2 OSDSYS browser");

        if pad(0).down(Btn::Start) && pad(0).just_pressed(Btn::Select) {
            System::exit_to_browser();
        }
    }
}
```

---

## Level 6 — Real Internet: HTTPS (TLS 1.3), JSON, HTML & Runtime PNG/JPEG Images

Demonstrates the full modern internet stack on PS2: non-blocking DHCP, **native TLS 1.3 HTTPS (`ps2-tls`)**, **zero-alloc JSON**, **HTML parsing**, and **downloading + decoding + uploading `PNG`/`JPEG` into a 128×128 VRAM slot**.

```rust
#![no_std]
#![no_main]

use core::cell::UnsafeCell;
use ps2::draw::{Color, Draw, Sprite};
use ps2::net::{ip_config, json, start_with_bundle, Http, NetIrxBundle};
use ps2::prelude::*;
use ps2::raw::engine::html::HtmlDocument;
use ps2::raw::engine::image_decode::decode_image_auto;
use ps2::raw::engine::image_scale::{downsample_rgba_into_stride, fit_dimensions};

static NET_IRX: NetIrxBundle<'static> = embed_net_irx!("irx");

// Heavy buffers ALWAYS live in static storage (never on the EE stack!)
struct NetMemory {
    http_buf: [u8; 256 * 1024],
    decode_scratch: [u8; 512 * 1024],
    slot_128: [u8; 128 * 128 * 4],
    doc: HtmlDocument<256, 64>,
}
struct NetCell(UnsafeCell<NetMemory>);
unsafe impl Sync for NetCell {}

static NET_MEM: NetCell = NetCell(UnsafeCell::new(NetMemory {
    http_buf: [0; 256 * 1024],
    decode_scratch: [0; 512 * 1024],
    slot_128: [0; 128 * 128 * 4],
    doc: HtmlDocument::new(),
}));

#[ps2::main(resolution = "640x448p", depth = 16)]
fn main() {
    // 1. Start DHCP without blocking the 60 FPS loop
    let _ = start_with_bundle(&NET_IRX);
    let img_slot = Draw::create_rgba_texture("web_img", 128, 128);
    let mut img_dims: (u16, u16) = (0, 0);
    let mut status_text = "Waiting for DHCP...";

    while next_frame() {
        set_clear_color(rgb(14, 18, 28));
        let online = ip_config().is_some_and(|c| c.ip.0 != [0, 0, 0, 0]);
        let mem = unsafe { &mut *NET_MEM.0.get() };

        // Press [X]: Fetch a modern HTTPS page (TLS 1.3 + auto GZIP) and parse HTML
        if online && pad(0).just_pressed(Btn::Cross) {
            match Http::get_truncated("https://example.com/", &mut mem.http_buf) {
                Ok((res, _trunc)) => {
                    mem.doc.parse_html(res.body, 74);
                    status_text = if res.is_https { "HTTPS TLS 1.3 OK!" } else { "HTTP OK!" };
                }
                Err(_) => status_text = "HTTPS request failed",
            }
        }

        // Press [Triangle]: Consume a JSON API with zero heap allocations
        if online && pad(0).just_pressed(Btn::Triangle) {
            if let Ok(res) = Http::get("https://httpbin.org/json", &mut mem.http_buf) {
                if let Ok(s) = core::str::from_utf8(res.body) {
                    let _slideshow = json::get_raw(s, "slideshow");
                    status_text = "HTTPS JSON received and parsed!";
                }
            }
        }

        // Press [Square]: Download a PNG/JPEG from the web and upload directly to GS VRAM
        if online && pad(0).just_pressed(Btn::Square) {
            if let (Some(tex), Ok(res)) = (img_slot, Http::get("http://pudim.com.br/pudim.jpg", &mut mem.http_buf)) {
                if let Ok(meta) = decode_image_auto(res.body, &mut mem.decode_scratch) {
                    let (fw, fh) = fit_dimensions(meta.width, meta.height, 128, 128);
                    downsample_rgba_into_stride(
                        &mem.decode_scratch[..meta.byte_len],
                        meta.width, meta.height, fw, fh, 128,
                        &mut mem.slot_128,
                    );
                    if Draw::update_rgba_texture(tex, &mem.slot_128) {
                        img_dims = (fw, fh);
                        status_text = "JPEG decoded into VRAM!";
                    }
                }
            }
        }

        text!(20, 16, CYAN, "Net: {} | {}", if online { "ONLINE" } else { "DHCP..." }, status_text);
        text!(20, 36, GRAY, "[X] HTTPS HTML  [Triangle] HTTPS JSON  [Square] Fetch JPEG");

        // Render first lines of parsed HTML
        for i in 0..mem.doc.line_count.min(12) {
            text!(20, 66.0 + (i as f32) * 16.0, WHITE, "{}", mem.doc.lines[i].as_str());
        }

        // Render runtime-decoded image using neutral 1.0x tint (128, 128, 128)
        if let Some(tex) = img_slot {
            if img_dims.0 > 0 {
                Sprite::region(tex, [0, 0, img_dims.0, img_dims.1])
                    .at(480.0, 80.0)
                    .tint(Color::NEUTRAL_TINT)
                    .draw();
            }
        }
    }
}
```

---

## Level 7 — Advanced Hardware: `PSMCT32` Canvas, 16 KB Scratchpad, VU1 & Profiling

Pushing real PlayStation 2 hardware to the limit:
1. **Real-time software canvas (`create_rgba_texture` + `update_rgba_texture`)** — just like `examples/raytracer-room`.
2. **256 particles inside 16 KB Scratchpad RAM (`0x7000_0000`, zero cache misses)**.
3. **Microsecond profiling via EE `Timer1` (`ps2::hw::timer::scope_us`)**.
4. **Custom VU1 VLIW microcode (`VuProgramBuilder`)** and direct `GifPacket<2048>` access via `ps2::frame(|app| ...)`.

```rust
#![no_std]
#![no_main]

use core::cell::UnsafeCell;
use ps2::draw::{BlendMode, Color, Draw, Sprite};
use ps2::hw::timer::scope_us;
use ps2::particles::{ParticleEmitter, ParticleSpawnConfig};
use ps2::prelude::*;
use ps2::raw::vu::vu1_asm::{lower, upper, Dest, Vf, VuProgramBuilder};

const W: usize = 128;
const H: usize = 128;

#[repr(C, align(16))]
struct CanvasCell(UnsafeCell<[u8; W * H * 4]>);
unsafe impl Sync for CanvasCell {}
static CANVAS: CanvasCell = CanvasCell(UnsafeCell::new([0u8; W * H * 4]));

#[ps2::main(resolution = "640x448p")]
fn main() {
    let canvas_tex = Draw::create_rgba_texture("plasma", W as u16, H as u16).unwrap();

    // On real PS2 (MIPS), places 256 particles directly in 16 KB Scratchpad RAM (0x7000_0000)
    #[cfg(target_arch = "mips")]
    let emitter: &mut ParticleEmitter<256> = unsafe { ps2::particles::init_scratchpad_emitter(0xCAFE_BABE) };
    #[cfg(not(target_arch = "mips"))]
    let mut host_emitter = ParticleEmitter::<256>::new(0xCAFE_BABE);
    #[cfg(not(target_arch = "mips"))]
    let emitter = &mut host_emitter;

    // Assemble a custom VU1 microprogram in pure Rust
    let mut vu_prog = VuProgramBuilder::<32>::new();
    let _ = vu_prog.push(upper::add(Dest::XYZW, Vf(3), Vf(1), Vf(2)), lower::nop());
    let _ = vu_prog.nop_e_nop();
    let _ = vu_prog.nop_nop();

    let mut frame_idx = 0u32;

    while next_frame() {
        set_clear_color(rgb(8, 10, 18));
        frame_idx = frame_idx.wrapping_add(1);

        // 1. Profile procedural plasma generation on the R5900 in microseconds
        let gen_us = scope_us(|| {
            let px = unsafe { &mut *CANVAS.0.get() };
            for y in 0..H {
                for x in 0..W {
                    let off = (y * W + x) * 4;
                    px[off] = ((x as u32).wrapping_add(frame_idx * 2) & 0xFF) as u8;
                    px[off + 1] = ((y as u32).wrapping_add(frame_idx) & 0xFF) as u8;
                    px[off + 2] = (((x ^ y) as u32).wrapping_add(frame_idx) & 0xFF) as u8;
                    px[off + 3] = 0x80; // Native GS alpha = 100% opaque
                }
            }
        });

        // 2. DMA upload to VRAM and display at 2x scale
        let px_ref = unsafe { &*CANVAS.0.get() };
        let _ = Draw::update_rgba_texture(canvas_tex, px_ref);
        Sprite::new(canvas_tex).at(40.0, 96.0).scale(2.0).tint(Color::NEUTRAL_TINT).draw();

        // 3. Scratchpad RAM particles (hold [X] to emit)
        if pad(0).down(Btn::Cross) {
            emitter.emit(6, &ParticleSpawnConfig {
                origin: [460.0, 240.0, 0.0],
                vel_min: [-90.0, -140.0, 0.0],
                vel_max: [90.0, -40.0, 0.0],
                life_secs: 1.1,
                size_start: 10.0,
                size_end: 2.0,
                color_start: YELLOW,
                color_end: rgba(255, 60, 20, 0),
            });
        }
        emitter.step(dt(), [0.0, 220.0, 0.0]);

        // Single-lock Ps2App access: reuses the engine's GifPacket<2048> (zero stack!)
        // Submitted automatically over DMAC Ch2 (PATH3) at frame end.
        ps2::frame(|app| {
            let ui = app.ui;
            let (_, pkt) = app.dma_staging_buffers();
            emitter.render_2d(pkt, &ui, BlendMode::Additive);
        });

        text!(24, 20, WHITE, "Low-Level HW | Plasma CPU: {} us | SPR Particles: {}", gen_us, emitter.active_count());
        text!(24, 42, CYAN, "VU1 Microprog: {} bundles | Scratchpad: {} KB | Hold [X]", vu_prog.len(), ps2::hw::memory::scratchpad_total_bytes() / 1024);
    }
}
```
