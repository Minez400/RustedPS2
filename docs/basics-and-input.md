# Basics, Loop, Input & Console UI

> **Imports:** `use ps2::prelude::*;` (everything below is in the prelude; USB HID is in `ps2::input`).

Learn how the 60 FPS frame loop works, how to read DualShock 2 controllers (including analog pressure and rumble), and how to build controller-driven menus.

---

## 1. The 60 FPS Main Loop

`#[ps2::main]` initializes the GS, double buffering, Z-buffer, Panic Screen, and `data.rpak`. Calling `while next_frame()` syncs to VBlank, polls controllers, pumps audio, and swaps framebuffers automatically.

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(resolution = "640x448p", depth = 16, clear_color = 0x0A1228, debug_toggle = "select")]
fn main() {
    while next_frame() {
        let elapsed = fmt_time_mmss(elapsed_secs());
        let mem = memory_stats();

        text!(16, 16, WHITE, "Time: {} | {:.1} FPS ({:.2} ms)", elapsed.as_str(), fps(), frame_time_ms());
        text!(16, 36, CYAN, "EE Free: {} KB | VRAM Free: {} KB", mem.ee_free_kb(), mem.vram_free_kb());
    }
}
```

### Frame & Telemetry API

| Function / Type | What it does | Example |
|---|---|---|
| `next_frame() -> bool` | Swaps buffers on VSync, polls pads, pumps `Synth`/`Music` | `while next_frame() { ... }` |
| `dt() -> f32` | Seconds since previous frame (safely clamped) | `x += speed * dt();` |
| `fps()` / `frame_time_ms()` | Smoothed FPS and last frame time in ms | `fps()` |
| `elapsed_secs()` / `frame_count()` | Total uptime seconds and monotonic frame counter | `sin(elapsed_secs())` |
| `free_ram_kb()` / `free_vram_kb()` | Quick free EE RAM / GS VRAM readouts | `free_vram_kb()` |
| `memory_stats() -> MemoryStats` | Full EE, VRAM, and SPU2 memory snapshot | `let m = memory_stats();` |
| `StackStr<N>` / `StaticSlot<T>` | Zero-alloc stack string and safe static storage for large buffers | `static BUF: StaticSlot<[u8; 32768]> = ...;` |
| `fmt_time_mmss(s)` / `fmt_time_tenths(s)` | Formats seconds as `"MM:SS"` or `"MM:SS.d"` without heap | `fmt_time_mmss(95.0)` |

---

## 2. DualShock 2 Input (`pad(port)`)

Buttons (`Btn`): `Cross`, `Circle`, `Square`, `Triangle`, `Up`, `Down`, `Left`, `Right`, `Start`, `Select`, `L1`, `R1`, `L2`, `R2`, `L3`, `R3`.

```rust
let p = pad(0);

// Combined D-Pad + left analog stick in [-1.0..=1.0]
let [mx, my] = p.move_axis();
player_x += mx * 180.0 * dt();
player_y += my * 180.0 * dt();

// Edge trigger (true only on the press frame)
if p.just_pressed(Btn::Cross) {
    jump();
    p.rumble_pulse(true, 160, 0.12); // auto-stops after 120 ms
}

// DualShock 2 analog button pressure (0.0..=1.0)
let throttle = p.pressure_f32(Btn::R2);
```

### Controller & USB HID API

| Method / Type | What it does | Example |
|---|---|---|
| `pad(port).is_connected()` | Checks if a pad is plugged into port `0` or `1` | `pad(0).is_connected()` |
| `.down(btn)` / `.just_pressed(btn)` / `.just_released(btn)` | Held state and single-frame edge triggers | `p.just_pressed(Btn::Start)` |
| `.nav_just_pressed(btn)` | D-Pad + left stick with auto-repeat for menus | `p.nav_just_pressed(Btn::Down)` |
| `.move_axis()` / `.move_vec2()` | Combined D-Pad + left stick movement vector | `let mv = p.move_vec2();` |
| `.left_stick_radial()` / `.right_stick_radial()` | Analog sticks with smooth radial deadzone | `let [rx, ry] = p.right_stick_radial();` |
| `.pressure_u8(btn)` / `.pressure_f32(btn)` | DualShock 2 analog pressure (`0..=255` or `0.0..=1.0`) | `p.pressure_f32(Btn::Cross)` |
| `.rumble(small, large)` / `.rumble_pulse(small, large, secs)` | Continuous or auto-stopping vibration | `p.rumble_pulse(true, 180, 0.15)` |
| `ps2::pads::open_multitap(port)` | Enables Multitap (up to 8 controllers) | `let _ = open_multitap(0);` |
| `ps2::input::UsbKeyboard` / `UsbMouse` | USB HID keyboard (`read_char()`) and mouse (`read()`) | `UsbKeyboard::open()` |

---

## 3. Console Menus (`UiMenu`)

Zero-allocation interactive menus with actions, toggles, sliders, and selectors out of the box:

```rust
let mut menu = UiMenu::new([
    UiItem::toggle("GS Fog", true),
    UiItem::slider("Volume", 80, 0, 100, 5),
    UiItem::selector("Shadows", 0, &["ALPHA", "DARKEN", "OFF"]),
    UiItem::action("Start Game"),
])
.with_max_visible(6);

while next_frame() {
    match menu.update_p0() {
        UiEvent::Moved(_) => Synth::play(SynthPreset::Click),
        UiEvent::Changed { index: 1, value } => Music::set_volume(value as f32 / 100.0),
        UiEvent::Activated(3) => start_game(),
        UiEvent::Cancelled => close_menu(),
        _ => {}
    }
    menu.draw(140.0, 90.0, 360.0);
}
```

| Method | What it does |
|---|---|
| `UiMenu::new([UiItem; N])` | Builds a static menu (`action`, `toggle`, `slider`, `selector`) |
| `.with_max_visible(n)` / `.with_theme(UiTheme)` | Enables scrolling and customizes colors/row height |
| `.update_p0() -> UiEvent` | Polls controller 0 (`Moved`, `Changed`, `Activated`, `Cancelled`, `None`) |
| `.draw(x, y, width)` | Renders panel, highlight, and slider bars |
| `.set_toggle` / `.set_slider` / `.set_selector` / `.value_i32(idx)` | Reads or syncs item values from code |

---

**Next →** **[2D, Sprites & Text](2d-sprites-and-text.md)** · **[Docs Index](README.md)**
