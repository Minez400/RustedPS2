# Cookbook RustedPS2 — Parte 2: Sistema, Internet & Hardware Avançado (Níveis 5 a 7)

> **Parte anterior ←** **[Parte 1: Do Hello World ao 3D Completo (Níveis 1 a 4)](01-basico-ao-3d.md)**

---

## Nível 5 — Armazenamento: Memory Card com Ícone 3D, USB, HDD e RTC

Mostra como salvar progresso no **Memory Card (`mc0:`)** com `icon.sys` + cubo 3D oficial do OSDSYS, montar pendrive **USB (`mass:`)** e **HD interno (`hdd0:`/`pfs0:`)**, e ler o **relógio RTC** do console.

```rust
#![no_std]
#![no_main]

use core::cell::UnsafeCell;
use ps2::fs::{Fs, HddIrxBundle, OpenFlags, UsbIrxBundle, VfsReadSeek};
use ps2::mc::{write_cube_icon, McIconSys, McPort};
use ps2::prelude::*;
use ps2::system::System;

// Embute IRXs opcionais das pastas locais (zero build.rs!)
static USB_IRX: UsbIrxBundle<'static> = embed_usb_irx!("irx");
static HDD_IRX: HddIrxBundle<'static> = embed_hdd_irx!("irx");

// Buffer estático (36 KB) para gerar o ícone 3D sem sobrecarregar a stack do EE!
struct StaticBuf(UnsafeCell<[u8; 36 * 1024]>);
unsafe impl Sync for StaticBuf {}
static ICO_BUF: StaticBuf = StaticBuf(UnsafeCell::new([0u8; 36 * 1024]));

#[ps2::main]
fn main() {
    let mc = McPort::SLOT0;
    let mc_ok = mc.init().is_ok();
    let usb_status = Fs::mount_mass_with(&USB_IRX);
    let hdd_status = Fs::mount_hdd_with(&HDD_IRX);
    let mut saved_msg = "Aperte [X] para salvar no mc0:";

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
                        saved_msg = "Salvo com icone 3D em mc0:/BASCUS-99999RUST!";
                    }
                }
            }
        }

        // Leitura rápida de arquivo de texto em pendrive USB (`mass:/hello.txt`)
        if pad(0).just_pressed(Btn::Triangle) {
            #[cfg(target_arch = "mips")]
            if let Ok(mut f) = Fs::open("mass:/hello.txt", OpenFlags::RDONLY) {
                let mut tmp = [0u8; 64];
                let _ = f.read(&mut tmp);
                saved_msg = "Arquivo mass:/hello.txt lido com sucesso!";
            }
        }

        if let Some(dt_now) = System::clock() {
            text!(24, 24, CYAN, "RTC: {:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                dt_now.year, dt_now.month, dt_now.day, dt_now.hour, dt_now.minute, dt_now.second);
        }
        text!(24, 56, WHITE, "MC0: {} | USB: {:?} | HDD: {:?}", mc_ok, usb_status, hdd_status);
        text!(24, 92, YELLOW, "{}", saved_msg);
        text!(24, 130, GRAY, "START+SELECT: Voltar ao navegador OSDSYS do PS2");

        if pad(0).down(Btn::Start) && pad(0).just_pressed(Btn::Select) {
            System::exit_to_browser();
        }
    }
}
```

---

## Nível 6 — Internet Real: HTTPS (TLS 1.3), JSON, HTML e Imagens PNG/JPEG em Runtime

Demonstra a pilha completa de internet moderna no PS2: boot DHCP não-bloqueante, requisição **HTTPS (TLS 1.3 nativo via `ps2-tls`)**, leitura de **JSON zero-alloc**, parsing de **HTML** e **download + decodificação + upload dinâmico de `PNG`/`JPEG` para um slot 128×128 na VRAM**!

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

// Buffers pesados SEMPRE em armazenamento estático (nunca na stack do EE!)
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
    // 1. Dispara DHCP sem travar os 60 FPS
    let _ = start_with_bundle(&NET_IRX);
    let img_slot = Draw::create_rgba_texture("web_img", 128, 128);
    let mut img_dims: (u16, u16) = (0, 0);
    let mut status_text = "Aguardando DHCP...";

    while next_frame() {
        set_clear_color(rgb(14, 18, 28));
        let online = ip_config().is_some_and(|c| c.ip.0 != [0, 0, 0, 0]);
        let mem = unsafe { &mut *NET_MEM.0.get() };

        // Aperte [X]: Baixa uma página HTTPS moderna (TLS 1.3 + GZIP automático) e faz parse HTML
        if online && pad(0).just_pressed(Btn::Cross) {
            match Http::get_truncated("https://example.com/", &mut mem.http_buf) {
                Ok((res, _trunc)) => {
                    mem.doc.parse_html(res.body, 74);
                    status_text = if res.is_https { "HTTPS TLS 1.3 OK!" } else { "HTTP OK!" };
                }
                Err(_) => status_text = "Falha na requisicao HTTPS",
            }
        }

        // Aperte [Triangulo]: Exemplo de consumo de API JSON zero-alloc
        if online && pad(0).just_pressed(Btn::Triangle) {
            if let Ok(res) = Http::get("https://httpbin.org/json", &mut mem.http_buf) {
                if let Ok(s) = core::str::from_utf8(res.body) {
                    let _slideshow = json::get_raw(s, "slideshow");
                    status_text = "JSON HTTPS recebido e lido!";
                }
            }
        }

        // Aperte [Quadrado]: Baixa um PNG/JPEG da web e sobe direto para a VRAM do GS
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
                        status_text = "Imagem JPEG decodificada na VRAM!";
                    }
                }
            }
        }

        text!(20, 16, CYAN, "Rede: {} | {}", if online { "ONLINE" } else { "DHCP..." }, status_text);
        text!(20, 36, GRAY, "[X] HTTPS HTML  [Triangulo] HTTPS JSON  [Quadrado] Baixar JPEG");

        // Renderiza primeiras linhas do HTML
        for i in 0..mem.doc.line_count.min(12) {
            text!(20, 66.0 + (i as f32) * 16.0, WHITE, "{}", mem.doc.lines[i].as_str());
        }

        // Renderiza imagem baixada em runtime com tint neutro (128,128,128)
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

## Nível 7 — Hardware Avançado: Canvas `PSMCT32`, Scratchpad 16 KB, VU1 e Profiling

Para extrair o máximo do hardware real do PlayStation 2:
1. **Canvas de software em tempo real (`create_rgba_texture` + `update_rgba_texture`)** — igual ao `examples/raytracer-room`.
2. **256 partículas direto na Scratchpad RAM (`0x7000_0000`, 16 KB on-chip sem cache miss)**.
3. **Profiling de ciclos em microssegundos via EE `Timer1` (`ps2::hw::timer::scope_us`)**.
4. **Assembler VLIW de microprogramas VU1 (`VuProgramBuilder`)** e acesso direto ao `GifPacket<2048>` via `ps2::frame(|app| ...)`.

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

    // No PS2 real (MIPS), aloca as 256 partículas dentro da Scratchpad RAM 16 KB (0x7000_0000)!
    #[cfg(target_arch = "mips")]
    let emitter: &mut ParticleEmitter<256> = unsafe { ps2::particles::init_scratchpad_emitter(0xCAFE_BABE) };
    #[cfg(not(target_arch = "mips"))]
    let mut host_emitter = ParticleEmitter::<256>::new(0xCAFE_BABE);
    #[cfg(not(target_arch = "mips"))]
    let emitter = &mut host_emitter;

    // Montagem de microprograma customizado da VU1 em Rust puro
    let mut vu_prog = VuProgramBuilder::<32>::new();
    let _ = vu_prog.push(upper::add(Dest::XYZW, Vf(3), Vf(1), Vf(2)), lower::nop());
    let _ = vu_prog.nop_e_nop();
    let _ = vu_prog.nop_nop();

    let mut frame_idx = 0u32;

    while next_frame() {
        set_clear_color(rgb(8, 10, 18));
        frame_idx = frame_idx.wrapping_add(1);

        // 1. Mede em microssegundos o tempo de geração do plasma procedural na CPU R5900
        let gen_us = scope_us(|| {
            let px = unsafe { &mut *CANVAS.0.get() };
            for y in 0..H {
                for x in 0..W {
                    let off = (y * W + x) * 4;
                    px[off] = ((x as u32).wrapping_add(frame_idx * 2) & 0xFF) as u8;
                    px[off + 1] = ((y as u32).wrapping_add(frame_idx) & 0xFF) as u8;
                    px[off + 2] = (((x ^ y) as u32).wrapping_add(frame_idx) & 0xFF) as u8;
                    px[off + 3] = 0x80; // Alpha nativo GS = 100% opaco!
                }
            }
        });

        // 2. Upload DMA para a VRAM e exibição em escala 2x
        let px_ref = unsafe { &*CANVAS.0.get() };
        let _ = Draw::update_rgba_texture(canvas_tex, px_ref);
        Sprite::new(canvas_tex).at(40.0, 96.0).scale(2.0).tint(Color::NEUTRAL_TINT).draw();

        // 3. Partículas na Scratchpad RAM (emite ao segurar [X])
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

        // Acesso single-lock ao Ps2App: reutiliza o GifPacket<2048> do motor (zero stack!)
        // O motor envia automaticamente via DMAC Ch2 (PATH3) no fim do frame.
        ps2::frame(|app| {
            let ui = app.ui;
            let (_, pkt) = app.dma_staging_buffers();
            emitter.render_2d(pkt, &ui, BlendMode::Additive);
        });

        text!(24, 20, WHITE, "Hardware Low-Level | Plasma CPU: {} us | Particulas SPR: {}", gen_us, emitter.active_count());
        text!(24, 42, CYAN, "VU1 Microprog: {} bundles | Scratchpad: {} KB | Segure [X]", vu_prog.len(), ps2::hw::memory::scratchpad_total_bytes() / 1024);
    }
}
```
