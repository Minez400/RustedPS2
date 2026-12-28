# Debug, Scratchpad Particles & Hardware

> **Imports:** `Debug` and `debug_line!` are in `ps2::prelude::*`. Low-level modules live under `ps2::particles`, `ps2::hw`, and `ps2::raw`.

---

## 1. Live Debug Overlay, 3D Colliders & Panic Screen

```rust
use ps2::prelude::*;
use ps2::hw::timer;

Debug::toggle_on(Btn::Select);
Debug::draw_colliders(true);

while next_frame() {
    // Measure exact microsecond cost via EE Hardware Timer1
    let ai_us = timer::scope_us(|| update_ai());

    let stats = Debug::render_stats();
    debug_line!("AI: {} us | Tris: {}", ai_us, stats.triangles);
    Debug::draw_box_3d([0.0, 1.0, 0.0], [0.5, 0.5, 0.5], GREEN);
}
```

| Function / Macro | What it does |
|---|---|
| `Debug::toggle_on(Btn)` / `Debug::show(bool)` | Toggles live FPS, CPU%, free RAM/VRAM, and draw call overlay |
| `debug_line!("fmt", ...)` | Appends custom zero-alloc lines to the debug overlay |
| `Debug::draw_line_3d(a, b, col)` / `draw_box_3d(c, half, col)` | Draws 3D wireframe lines and boxes |
| `Debug::draw_colliders(bool)` / `Debug::render_stats()` | Visualizes all active AABB colliders and returns `RenderStats` |
| `Debug::trigger_panic(source, detail)` | Displays the isolated-stack Panic Screen and halts safely |

---

## 2. 16 KB Scratchpad RAM Particles (`ps2::particles`)

The Emotion Engine has **16 KB of 1-cycle Scratchpad SRAM at `0x7000_0000`**, ideal for `ParticleEmitter<256>` (~12 KB) with zero cache misses:

```rust
use ps2::particles::{ParticleEmitter, ParticleSpawnConfig};

#[cfg(target_arch = "mips")]
let emitter: &mut ParticleEmitter<256> = unsafe { ps2::particles::init_scratchpad_emitter(0xCAFE) };

emitter.emit(8, &ParticleSpawnConfig {
    origin: [320.0, 224.0, 0.0],
    vel_min: [-80.0, -140.0, 0.0],
    vel_max: [80.0, -40.0, 0.0],
    life_secs: 1.0,
    size_start: 10.0,
    size_end: 2.0,
    color_start: YELLOW,
    color_end: rgba(255, 60, 20, 0),
});
emitter.step(dt(), [0.0, 220.0, 0.0]);

ps2::frame(|app| {
    let ui = app.ui;
    let (_, pkt) = app.dma_staging_buffers();
    emitter.render_2d(pkt, &ui, BlendMode::Additive);
});
```

---

## 3. Low-Level Hardware (`ps2::hw`, `ps2::frame`) & Native IOP Drivers

| Namespace / Command | What it does |
|---|---|
| `ps2::hw::gs` | `set_dither(bool)`, `set_bgcolor(Rgba32)`, `vram_usage()` |
| `ps2::hw::cpu` | `cop0_count()`, `ee_info()`, `flush_dcache()` |
| `ps2::hw::timer` | Hardware `Timer1`/`Timer2` and `scope_us(\|\| work()) -> u64` |
| `ps2::hw::memory` / `spu2` | `ee_layout()`, `scratchpad_total_bytes()` (`16384`), `spu2::free_bytes()` |
| `ps2::frame(\|app\| ...)` | Single-lock access to `&mut Ps2App` for custom `GifPacket` or `vram_mut()` |
| `ps2::raw::*` | Direct re-exports of internal crates (`hal`, `dma`, `gs`, `vu`, `io`, `tls`, `formats`, `engine`) |
| `rps2 build-irx` / `rps2 check-irx <mod.irx>` | Compiles and verifies pure-Rust MIPS-I IOP `.irx` modules under `iop/` |

---

**Prev ←** **[Saves, Files & Networking](saves-files-and-net.md)** · **[Docs Index](README.md)**
