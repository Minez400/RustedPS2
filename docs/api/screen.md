# Screen, Resolutions & Color (`ps2::screen`)

`Partially in prelude` · `use ps2::screen::*;`

Graphics Synthesizer video mode control (22 resolutions), GS-native color helpers (`0..=0x80`), offscreen render targets (`RenderTarget`), and VRAM management.

---

## When to Use

Use `Screen`, `Res`, and `Color`/`Rgba32` to switch resolutions at runtime, toggle 16-bit dithering, convert sRGB colors properly for GS `Modulate` (`to_tint()` / `tint_rgb()`), and render Picture-in-Picture or post-processing effects with `RenderTarget`.

---

## Example

```rust
use ps2::prelude::*;
use ps2::screen::{Screen, RenderTarget};

Screen::set_dither(false); // crisp flat colors in 16-bit mode
set_resolution(Res::Ntsc640x448Progressive);

let bg = Color::from_hex_rgb(0x141824);
let ink = rgb(220, 235, 255).to_tint(); // 0..=128 for Sprite/Text
let fade = CYAN.with_alpha_f32(0.5);    // alpha 0x40 (50% on GS)
```

---

## API Reference — Screen & Resolutions

| Function / Method | Description | Quick Example |
| :--- | :--- | :--- |
| `Screen::clear(color: Rgba32)` | Clears the active framebuffer with `color` | `Screen::clear(BLACK)` |
| `Screen::set_dither(enabled: bool)` | Enables/disables GS 4×4 dithering (useful with `depth = 16`) | `Screen::set_dither(false)` |
| `set_clear_color(color: Rgba32)` | Sets automatic clear color for each `next_frame()` | `set_clear_color(rgb(10, 18, 40))` |
| `set_resolution(res: Res)` | Reconfigures CRTC + Framebuffers + Z-Buffer at runtime | `set_resolution(Res::Ntsc640x448Progressive)` |
| `resolution() -> Res` | Returns active video mode (`Res`) | `resolution()` |
| `resolution_name() -> &'static str` | Human-readable mode name (e.g. `"640x448p"`) | `resolution_name()` |
| `screen_size() -> (u16, u16)` | Active width and height in pixels `(w, h)` | `let (sw, sh) = screen_size();` |

### Curated Resolutions (`Res`)
`Ntsc320x224`, `Ntsc320x240`, `Ntsc512x448`, `Ntsc640x224`, `Ntsc640x448`, `Ntsc640x448Progressive` (`480p`), `Pal320x256`, `Pal640x512`, `Pal640x512Progressive`, `Dtv720p` (`1280x720p`), `Dtv1080i` (`1920x1080i`), `Vga640x480`, `Svga800x600`, `Xga1024x768`, and more.

---

## API Reference — Colors (`Rgba32` & `Color`)

| Function / Method | Description | Quick Example |
| :--- | :--- | :--- |
| `rgb(r, g, b) -> Rgba32` | Opaque color (`a = 0x80`) for 2D/3D primitives | `rgb(83, 83, 83)` |
| `rgba(r, g, b, a) -> Rgba32` | Color with explicit GS alpha (`0..=0x80`) | `rgba(20, 24, 36, 0x60)` |
| `rgba8(r, g, b, a_0_to_255) -> Rgba32` | Converts standard 8-bit alpha (`0..=255`) into GS alpha (`0..=0x80`) | `rgba8(20, 24, 36, 200)` |
| `tint_rgb(r, g, b) -> Rgba32` | Converts sRGB `0..=255` into GS `Modulate` tint (`0..=128`) | `tint_rgb(83, 83, 83)` |
| `Color::from_hex_rgb(hex: u32) -> Rgba32` | Opaque color from `0xRRGGBB` | `Color::from_hex_rgb(0xF7F7F7)` |
| `Color::tint_hex(hex: u32) -> Rgba32` | `Modulate` tint from `0xRRGGBB` | `Color::tint_hex(0xE8EAED)` |
| `Color::NEUTRAL_TINT` | Neutral `1.0×` tint (`128, 128, 128, 0x80`) | `Sprite::new(tex).tint(Color::NEUTRAL_TINT)` |
| `lerp_color(a, b, t: f32) -> Rgba32` | Fixed-point linear interpolation between two colors | `lerp_color(day, night, blend)` |
| `col.with_alpha(a: u8) -> Rgba32` | Sets GS alpha channel (`0..=0x80`) | `WHITE.with_alpha(0x40)` |
| `col.with_alpha_f32(a: f32) -> Rgba32` | Sets normalized opacity (`0.0..=1.0`) | `CYAN.with_alpha_f32(0.75)` |
| `col.scale_rgb(factor: f32) -> Rgba32` | Multiplies RGB channels by `factor` | `col.scale_rgb(0.8)` |
| `col.brighten(delta: f32) -> Rgba32` | Lightens (`> 0`) or darkens (`< 0`) | `col.brighten(0.25)` |
| `col.to_tint() -> Rgba32` | Converts `0..=255` `Rgba32` into `0..=128` `Modulate` tint | `rgb(255, 200, 80).to_tint()` |

---

## API Reference — `RenderTarget` (Offscreen / PIP)

| Method | Description | Quick Example |
| :--- | :--- | :--- |
| `RenderTarget::create(w: u16, h: u16) -> Option<Self>` | Allocates an offscreen framebuffer in GS VRAM | `RenderTarget::create(160, 112)` |
| `rt.render(\|\| { ... })` | Redirects 2D/3D draw calls into `rt`'s texture | `rt.render(\|\| draw_scene())` |
| `rt.draw_at(x, y, w, h)` | Blits the captured `rt` onto the main screen | `rt.draw_at(460.0, 20.0, 160.0, 112.0)` |
| `rt.texture() -> TextureHandle` | Returns the `TextureHandle` for `Sprite` or `Material` | `rt.texture()` |
