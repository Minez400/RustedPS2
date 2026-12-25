# PlayStation 2 Architecture & Hardware in RustedPS2

RustedPS2 is designed with strictly separated `#![no_std]` layers that work for both **MIPS R5900 cross-compilation (`mipsel-sony-ps2-llvm`)** and **host PC unit tests** (`cargo test --workspace`).

---

## 1. Layers: 17 Crates + 7 Native IRXs (`iop/rps2-*`)

```mermaid
flowchart TD
    APP["Your Game / App (use ps2::prelude::* + #[ps2::main])"]
    APP --> PS2["ps2 (Ergonomic facade)"]
    APP --> MACROS["ps2-macros (#[ps2::main], embed_*_irx!)"]

    PS2 --> ENGINE["ps2-engine (Ps2App, 2D/3D, Physics, UiMenu, Synth, RenderTarget, HTML, PNG/JPEG)"]
    PS2 --> TLS["ps2-tls (Pure #![no_std] RFC 8446 TLS 1.3: X25519, ChaCha20, AES-GCM, X.509)"]
    PS2 --> IO["ps2-io (SIF RPC: Pad/Mtap, FILEIO, FILEXIO, USB, HDD, MC, AUDSRV, RTC, IPU, Net, HTTP, DNS, JSON)"]
    IO --> NET["ps2-net (Native EE TCP/IP: Ethernet, ARP, IPv4, DHCP, ICMP, UDP, TCP)"]

    ENGINE --> GS["ps2-gs (4 MB VRAM, LRU Pool, Swizzle, TEX0/ALPHA)"]
    ENGINE --> VU["ps2-vu (Vec2/Vec3/Quat/Mat4/Vec4, COP1 Trig, VU1 Shader3D, VuProgramBuilder)"]
    ENGINE --> IO

    GS --> DMA["ps2-dma (DMA Chains CNT/REF/END, VIF0/VIF1/GIF)"]
    VU --> DMA
    IO --> HAL["ps2-hal (EE R5900 MMIO, Syscalls, Crash Handlers, Timers, Threads, CRTC)"]
    DMA --> HAL

    HAL --> FMT["ps2-formats (Rgba32, Qword, .rpak, .ps2tex, .ps2mesh, .ps2font)"]
    ENGINE --> FMT
    IO --> FMT

    IOP["7 Native Rust IRXs (iop/rps2-* built on ps2-iop + ps2-irx)"] -.-> IO
    CLI["Host Tools: ps2-cli (rps2) · ps2-cooker · ps2-elf-check · ps2-debug-bridge"] -.-> FMT
```

---

## 2. PlayStation 2 Memory Map

Understanding where each resource lives prevents stack overflows, VRAM fragmentation, and frame drops:

| Region | Address / Size | Usage in RustedPS2 |
|---|---|---|
| **EE Main RAM** | `0x0010_0000` · **32 MB** | ELF code, static data, HTTP/HTML buffers, audio cache, main stack, and dedicated `PANIC_STACK`. |
| **EE Scratchpad (SPR)** | `0x7000_0000` · **16 KB** | On-chip SRAM with minimal latency (1 cycle). Ideal for `ParticleEmitter<256>` (`init_scratchpad_emitter`) and hot temporary buffers. |
| **GS eDRAM (VRAM)** | Private to GS · **4 MB** | Framebuffer A + Framebuffer B (double buffering), Z-Buffer, fonts, textures, `RenderTarget`s, and CLUTs (palettes). |
| **VU1 Micro / Data Mem** | `16 KB` code + `16 KB` data | VLIW microprograms (`vu1_shader3d` or `VuProgramBuilder`), MVP matrices, lights, and vertex batches sent via VIF1. |
| **IOP RAM** | I/O co-processor · **2 MB** | `.irx` drivers (DualShock, Memory Card, USB, HDD, Network `SMAP`/`PS2IP`/`PS2IPS`, `AUDSRV`), connected over **SIF DMA / SIF RPC**. |
| **SPU2 RAM** | Private to SPU2 · **2 MB** | ADPCM `.vag` samples (48 hardware voices) and PCM streaming ring buffer (`.wav`/`.ads`). |

### How much VRAM remains per video mode?
Total VRAM is always **4,096 KB (4 MB)**. Picking the right resolution and color depth dramatically changes texture headroom:

| Resolution | Depth | Framebuffers (2×) + Z-Buffer | Approx. free VRAM for textures |
|---|---|---|---|
| `320×240` (`240p`) | 32-bit | ~960 KB | **~3.1 MB** |
| `640×448` (`480i`/`480p`) | 32-bit | ~2,900 KB | **~1.1 MB** |
| `640×448` (`480i`/`480p`) | **16-bit** (`depth = 16`) | ~1,450 KB | **~2.6 MB** |
| `640×360` (`720p` 2×2) | 32-bit | ~2,300 KB | **~1.7 MB** |
| `960×540` (`1080i`) | **16-bit** (automatic) | ~2,700 KB | **~1.3 MB** |

> **Tip:** To reclaim space when switching levels or video modes, call `compact_vram()` or use a `VramBlockPool` with LRU eviction.

---

## 3. Per-Frame Rendering Pipeline

Each iteration of `while next_frame() { ... }`:

1. **Frame start:** Updates delta-time (`dt()`), FPS counter (`fps()`), polls DualShock 2 controllers (digital, analog, `0..=255` pressure), checks the `Debug::toggle_on(...)` shortcut, and pumps `Music` streaming outside interrupt-disabled sections.
2. **Game/app logic:** Calls to `draw_rect`, `Draw::*`, `Sprite`, `text!`, `draw_scene`, `draw_model`, and `Render3d::*` emit commands (or queue into `Layer::0..=7` when `enable_layers(true)` is active).
3. **DMA / VIF1 / GIF submission:**
   - **2D & UI:** Packed into `GifPacket` (PATH3 via DMAC Ch2 → GIF → GS) with state caching (`TEX0`, `ALPHA_1`, `CLAMP_1`) to minimize register switches.
   - **3D:** MVP matrices, lights, and vertices flow through **DMAC Ch1 → VIF1 → VU1** (`vu1_shader3d`), which transforms, lights, and executes `XGKICK` (PATH1) straight to the GS.
4. **Frame end (`next_frame`):** Flushes pending GIF packets, waits for VSync (`WaitVBlank`), swaps framebuffer pointers (`DISPFB` ↔ `FRAME_1`) tear-free, and updates CPU usage telemetry (`cpu_usage()`).

---

## 4. Critical PS2 Hardware Quirks Handled by the SDK

### A. Graphics Synthesizer Color & Alpha (`0..=0x80` and `Modulate`)
- **Alpha:** The GS treats `0x80` (`128`) as 100% opaque. Values above `0x80` are clamped by the SDK in `rgba(...)`.
- **Texture modulation (`TexFunction::Modulate`):** When drawing a textured quad or font glyph with vertex color `Rgba32`, the GS computes:
  $$C_{\text{final}} = \frac{C_{\text{texel}} \times C_{\text{vertex}}}{128}$$
  So `C_vertex = 128` preserves the exact texture color (`1.0×`), while `255` nearly doubles brightness (`1.99×`). Use `tint_rgb(r, g, b)`, `tint_hex(0xRRGGBB)`, and `Color::NEUTRAL_TINT`.

### B. `DMAC BUSERR` Protection & `ps2ips` Payload Limit
- The classic IOP `ps2ips` server uses a ~1 KB internal RPC buffer; `send`/`recv` calls larger than ~900 bytes corrupt the IOP stack or trigger EE `DMAC BUSERR`.
- RustedPS2's `ps2-io` segments TCP/UDP transfers into safe chunks up to **896 bytes** using 16-byte-aligned buffers and explicit D-Cache writebacks (`WritebackDcache`) before SIF RPC.

### C. Crash Handlers & Isolated-Stack Panic Screen
- During boot (`__rt::install_crash_handlers`), the runtime installs low-level MIPS exception handlers (Level 1 & Level 2) and DMAC `BUSERR` handling on a dedicated static stack (`PANIC_STACK`).
- Even if the main stack overflows or gets corrupted, the Panic Screen renders a full diagnostic report directly to GS VRAM without relying on `Ps2App`.

### D. Zero-Alloc TLS 1.3 Without `AtomicU32`
- The PS2's MIPS R5900 lacks LL/SC atomics (`max-atomic-width = 0`). The entire runtime (`ps2-tls`, `ps2::debug`, `ps2::net`) uses `ps2_hal::critical::without_interrupts` critical sections on MIPS and stores `TlsBuffers` (~36 KB) in static memory, eliminating heap allocations and stack overflows during HTTPS handshakes.

### E. Compact Boot Logo (`PSMT4`)
- The SDK startup splash uses a 4-bit indexed texture (`PSMT4` with 16-color CLUT), taking ~16 KB in the final binary, and is evicted from VRAM before handing control to user `main()`.
