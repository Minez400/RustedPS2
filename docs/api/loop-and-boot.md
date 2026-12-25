# Boot, Main Loop & Telemetry

`In prelude` · `use ps2::prelude::*;`

Application startup via `#[ps2::main(...)]`, frame loop/timing control, EE/VRAM/SPU2 memory telemetry, and zero-allocation stack string formatting.

---

## When to Use

Use these helpers in every RustedPS2 project to configure boot video/audio, run the 60 FPS loop (`while next_frame()`), read `dt()`/`fps()`, inspect memory budgets in real time, and format strings without heap allocation (`StackStr`).

---

## Example

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(
    resolution = "640x448p",
    depth = 16,
    clear_color = 0x0A1228,
    audio = true,
    boot_logo = true,
    debug_toggle = "select"
)]
fn main() {
    while next_frame() {
        let delta = dt();
        let m = memory_stats();
        let time = fmt_time_mmss(elapsed_secs());

        text!(16, 16, WHITE, "Time: {} | {:.1} FPS ({:.2} ms)", time.as_str(), fps(), frame_time_ms());
        text!(16, 34, CYAN, "EE Free: {} KB | VRAM Free: {} KB", m.ee_free_kb(), m.vram_free_kb());
        let _ = delta;
    }
}
```

---

## `#[ps2::main(...)]` Attributes

| Attribute | Accepted Values | Default | Description |
| :--- | :--- | :--- | :--- |
| `resolution` | `"320x224"`, `"640x448"`, `"640x448p"`, `"640x512"`, `"1280x720p"`, etc. | `"640x448"` | Sets the initial GS video mode. |
| `depth` | `16` or `32` | `32` | Framebuffer color depth (`16` frees ~1.7 MB extra VRAM). |
| `clear_color` | Hex `0xRRGGBB` | `0x000000` | Default clear color. |
| `audio` | `true` / `false` | `false` | Loads `rom0:LIBSD` + `rps2-audio.irx` and initializes SPU2 `Synth`/`Music`. |
| `boot_logo` | `true` / `false` | `true` | Shows or skips the RustedPS2 boot logo (`rustedps2.ini`). |
| `flicker_filter` | `true` / `false` | `false` | Vertical smoothing filter for interlaced modes (`448i`/`512i`). |
| `debug_toggle` | `"select"`, `"start"`, `"l3"`, `"r3"` | None | Button that toggles the live `Debug` telemetry overlay. |

---

## API Reference

| Function / Type | Description | Quick Example |
| :--- | :--- | :--- |
| `next_frame() -> bool` | Presents previous frame (VSync + swap), polls pads, pumps `Synth`/`Music`, and starts next frame | `while next_frame() { ... }` |
| `dt() -> f32` | Clamped elapsed time since the previous frame in seconds | `x += vel * dt();` |
| `fps() -> f32` | Smoothed frames-per-second readout | `fps()` |
| `frame_time_ms() -> f32` | Last frame duration in milliseconds (`16.67` = 60 FPS) | `frame_time_ms()` |
| `elapsed_secs() -> f32` | Total elapsed seconds since startup | `sin(elapsed_secs())` |
| `frame_count() -> u64` | Monotonic frame counter | `frame_count()` |
| `free_ram_kb() -> usize` | Estimated free EE RAM in KB (out of 32 MB) | `free_ram_kb()` |
| `free_vram_kb() -> usize` | Free GS VRAM in KB (out of 4096 KB) | `free_vram_kb()` |
| `memory_stats() -> MemoryStats` | Full snapshot (`ee_free_kb()`, `vram_free_kb()`, `spu2_free_kb()`, `ee_static_bytes`) | `let m = memory_stats();` |
| `StackStr<N>` | Fixed zero-alloc stack string (`new()`, `clear()`, `as_str()`, `core::fmt::Write`) | `let mut s = StackStr::<64>::new();` |
| `fmt_time_mmss(secs: f32) -> StackStr<16>` | Formats seconds as `"MM:SS"` without heap | `fmt_time_mmss(95.0)` |
| `fmt_time_tenths(secs: f32) -> StackStr<16>` | Formats seconds as `"MM:SS.d"` (tenths) | `fmt_time_tenths(42.3)` |
