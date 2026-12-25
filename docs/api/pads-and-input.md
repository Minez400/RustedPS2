# Controllers & Input (`ps2::pads` & `ps2::input`)

`In prelude` (`pad`, `Btn`, `PadHandle`) · Multitap & USB HID: `use ps2::pads::*;` · `use ps2::input::{UsbKeyboard, UsbMouse};`

Unified **DualShock 2** input (digital buttons, PS2-exclusive analog pressure sensitivity `0..=255`, analog sticks with radial deadzone, and timed rumble pulses), plus **Multitap** (up to 8 players) and **USB Keyboard/Mouse**.

---

## When to Use

- Read buttons, edge triggers (`just_pressed`/`just_released`), analog sticks, and button pressure on DualShock 2.
- Trigger haptic feedback with `rumble` or auto-stopping pulses (`rumble_pulse`) without manual timers.
- Support local multiplayer via Multitap (`ps2::pads`) or text/cursor input via USB keyboard and mouse (`ps2::input`).

---

## Example

```rust
use ps2::prelude::*;

let p0 = pad(0);

// Movement combining D-Pad + left analog stick
let mv = p0.move_vec2();
player_pos.x += mv.x * speed * dt();
player_pos.z += mv.y * speed * dt();

// Edge-triggered actions
if p0.just_pressed(Btn::Cross) {
    jump();
    p0.rumble_pulse(true, 140, 0.12); // rumbles for 120 ms then stops automatically
}

// Proportional throttle using DualShock 2 analog pressure sensitivity
let throttle = p0.pressure_f32(Btn::R2); // 0.0 ..= 1.0

// Menu navigation (D-Pad + analog stick under a single lock)
if p0.nav_just_pressed(Btn::Up) {
    selected = selected.saturating_sub(1);
}
```

---

## API Reference

### Buttons (`Btn`)

`Cross`, `Circle`, `Square`, `Triangle`, `Up`, `Down`, `Left`, `Right`, `Start`, `Select`, `L1`, `R1`, `L2`, `R2`, `L3`, `R3`.

### DualShock 2 (`pad(port: usize) -> PadHandle`)

| Method | Return | Description |
|---|---|---|
| `pad(port).is_connected()` | `bool` | Returns `true` if a controller is connected on port (`0` or `1`). |
| `.down(btn)` | `bool` | `true` while the button is held down. |
| `.just_pressed(btn)` / `.just_released(btn)` | `bool` | `true` only on the rising or falling edge frame. |
| `.any_down(&[Btn])` / `.any_pressed(&[Btn])` | `bool` | Checks if any button in the slice is held or just pressed. |
| `.nav_just_pressed(btn)` / `.analog_dir_just_pressed(btn)` | `bool` | `nav_just_pressed` combines D-Pad + left stick under one lock for menus. |
| `.left_stick()` / `.right_stick()` | `[f32; 2]` | Normalized axes `[-1.0 ..= +1.0]` (`stick_x()`, `stick_y()`). |
| `.left_stick_deadzone(dz)` / `.right_stick_deadzone(dz)` | `[f32; 2]` | Analog axes with linear deadzone applied. |
| `.left_stick_radial()` / `.right_stick_radial()` | `[f32; 2]` | Smooth radial deadzone with no diagonal snap. |
| `.dpad_axis()` / `.move_axis()` / `.move_2d()` | `[f32; 2]` | Combines D-Pad + left stick ready for movement. |
| `.left_stick_vec2()` / `.right_stick_vec2()` / `.move_vec2()` | `Vec2` | `Vec2` variants for direct vector math. |
| `.axis_buttons(neg, pos)` | `f32` (`-1..+1`) | Combines two opposite buttons (e.g. `L1`/`R1`) into a continuous axis. |
| `.pressure_u8(btn)` / `.pressure_f32(btn)` | `u8` / `f32` | DualShock 2 analog button pressure (`0..=255` / `0.0..=1.0`). |
| `.rumble(small, large)` | `()` | Controls small motor (`bool`) and large motor intensity (`0..=255`). |
| `.rumble_pulse(small, large, secs)` | `()` | Triggers timed vibration that turns off automatically after `secs`. |

### Multitap & USB Peripherals (`ps2::pads` & `ps2::input`)

| Function / Type | Description | Quick Example |
|---|---|---|
| `open_multitap(port)` / `has_multitap(port)` / `close_multitap(port)` | Enables and queries Multitap on ports `0`/`1` (up to 8 controllers). | `let _ = ps2::pads::open_multitap(0);` |
| `UsbKeyboard::open()` | Opens a USB HID keyboard (`read_char() -> Option<u8>`, `read_raw() -> Option<KbdRawKey>`). | `if let Some(ch) = kbd.read_char() {}` |
| `UsbMouse::init()` | Initializes a USB HID mouse (`read() -> Option<MouseData>`, `set_read_mode(mode)`). | `if let Some(m) = UsbMouse::read() {}` |

---

> **See also:** [Console UI](ui.md) · [Math (`analog_curve`)](math.md) · [Loop & Boot](loop-and-boot.md) · [API Index](README.md)
