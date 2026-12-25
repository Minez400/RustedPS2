# 2D Drawing, Sprites, TileMaps & Images (`ps2::draw`)

`Partially in prelude` · `use ps2::draw::*;`

GS-accelerated 2D rendering under a single lock (`Draw::batch`), fluent sprite builder (`Sprite`), animated sprite sheets (`SpriteSheet`/`SpriteAnim`), tile maps (`TileMap`), sortable layers (`Layer`), and runtime image decoding.

---

## When to Use

Use `Draw::batch` whenever drawing multiple rectangles, lines, circles, panels, or sprites in the same frame (eliminates per-primitive `DI`/`EI` lock overhead). Use `Sprite` for texture atlases and `load_image` for assets packed in `data.rpak`.

---

## Example

```rust
use ps2::prelude::*;

let atlas = load_image("dino_atlas.png");

Draw::batch(|d| {
    d.rect_gradient(0.0, 0.0, 640.0, 448.0, rgb(12, 20, 42), rgb(24, 42, 78))
     .panel(16.0, 16.0, 220.0, 48.0, rgba(10, 14, 24, 0x68), CYAN)
     .line(0.0, 340.0, 640.0, 340.0, WHITE)
     .circle(320.0, 220.0, 24.0, YELLOW, true);
});

Sprite::region(atlas, [0, 0, 44, 47])
    .at(68.0, 295.0)
    .size(44.0, 47.0)
    .tint(Color::NEUTRAL_TINT)
    .draw();
```

---

## API Reference — `Draw` & `DrawBatch`

Every method below is available both on `Draw::*` and chainable inside `Draw::batch(|d| d.*)`:

| Method / Signature | Description | Quick Example |
| :--- | :--- | :--- |
| `Draw::batch(f: FnOnce(&mut DrawBatch) -> R) -> R` | Opens a 2D batch under a single runtime lock | `Draw::batch(\|d\| { d.rect(...); })` |
| `d.pixel(x, y, color)` | Draws a 2D pixel | `d.pixel(10.0, 10.0, WHITE)` |
| `d.line(x0, y0, x1, y1, color)` | 2D line segment between two points | `d.line(0.0, 340.0, 640.0, 340.0, GRAY)` |
| `d.rect(x, y, w, h, color)` | Filled rectangle | `d.rect(20.0, 20.0, 100.0, 24.0, CYAN)` |
| `d.rect_of(r: Rect, color)` | Filled rectangle from a `Rect` | `d.rect_of(card, WHITE)` |
| `d.rect_outline(x, y, w, h, thickness, color)` | Hollow rectangle outline with configurable stroke width | `d.rect_outline(10.0, 10.0, 200.0, 80.0, 2.0, CYAN)` |
| `d.rect_gradient(x, y, w, h, top, bottom)` | Vertically Gouraud-shaded rectangle | `d.rect_gradient(0.0, 0.0, 640.0, 224.0, c1, c2)` |
| `d.panel(x, y, w, h, bg, border)` | UI panel with fill and 1px border | `d.panel(16.0, 16.0, 240.0, 60.0, bg, CYAN)` |
| `d.panel_of(r: Rect, bg, border)` | UI panel from a `Rect` | `d.panel_of(box_r, bg, border)` |
| `d.progress_bar(r: Rect, ratio, bg, fill)` | Progress bar (`ratio` in `0.0..=1.0`) | `d.progress_bar(bar, 0.75, GRAY, GREEN)` |
| `d.circle(cx, cy, radius, color, filled)` | Fast 2D circle (incremental sin/cos) | `d.circle(320.0, 224.0, 20.0, RED, true)` |
| `d.triangle(p0, p1, p2, colors, blend)` | 2D triangle with per-vertex colors and `BlendMode` | `d.triangle(a, b, c, [RED; 3], BlendMode::Alpha)` |
| `d.quad(corners, colors, blend)` | Arbitrary 4-corner quad (ideal for `Additive` particles) | `d.quad(q, [col; 4], BlendMode::Additive)` |
| `d.sprite(tex, x, y)` / `d.sprite_ex(tex, params)` | Draws a texture or UV region inside the same batch | `d.sprite_ex(atlas, params)` |

---

## API Reference — `Sprite`, Images & Layers

| Function / Method | Description | Quick Example |
| :--- | :--- | :--- |
| `load_image(name: &str) -> TextureHandle` | Loads an image from `data.rpak` into VRAM (`TextureHandle::INVALID` on error) | `load_image("hero.png")` |
| `try_load_image(name: &str) -> Result<TextureHandle, TextureError>` | Fallible version for explicit fallbacks | `try_load_image("bg.png")` |
| `Sprite::new(tex)` / `Sprite::region(tex, [u0, v0, u1, v1])` | Starts a full-texture or sub-region sprite builder | `Sprite::region(atlas, [0, 0, 32, 32])` |
| `.at(x, y)` / `.size(w, h)` / `.scale(s)` | Position, explicit size, or uniform scale | `.at(100.0, 80.0).scale(2.0)` |
| `.tint(color)` / `.filter(TexFilter)` / `.flip_x(bool)` / `.flip_y(bool)` / `.draw()` | GS `Modulate` tint, nearest/bilinear filter, flipping, and submission | `.tint(tint_rgb(255, 180, 100)).draw()` |
| `draw_nine_slice(tex, x, y, w, h, border)` | Scalable 9-slice panel without corner distortion | `draw_nine_slice(ui_tex, 20.0, 20.0, 300.0, 120.0, 8.0)` |
| `draw_billboard_3d(tex, pos, size, tint)` | 2D sprite placed in 3D space always facing the camera | `draw_billboard_3d(glow, pos, [1.0, 1.0], CYAN)` |
| `on_layer(id: u8, \|\| { ... })` | Groups draw calls into Z-ordered logical layers | `on_layer(1, \|\| draw_hud())` |
| `TileMap` / `SpriteSheet` / `SpriteAnim` | Tile grid rendering and frame-based animation | `ps2::draw::TileMap` |
