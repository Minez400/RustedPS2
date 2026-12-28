# 2D Graphics, Sprites, TileMaps & Text

> **Imports:** `use ps2::prelude::*;` (advanced helpers in `ps2::draw` and `ps2::screen`).

Learn how GS colors work, how to draw batched 2D primitives, animate sprites, render tilemaps, use layers, and draw crisp UTF-8 text.

---

## 1. Understanding PS2 Colors & Resolutions

On the PlayStation 2 Graphics Synthesizer:
- **Alpha goes from `0` to `0x80` (`128`)** — `0x80` is 100% opaque, `0x40` is 50%.
- **Texture/font modulation uses `128` as `1.0×`** — passing `WHITE` (`255`) doubles brightness! Always use `Color::NEUTRAL_TINT` or `tint_rgb(r, g, b)` on sprites.

```rust
let bg   = rgb(16, 24, 48);              // opaque (alpha = 0x80)
let glass = rgba8(12, 18, 36, 180);      // standard 0..=255 alpha converted to GS scale
let half = CYAN.with_alpha_f32(0.5);     // 50% opacity
let tint = tint_rgb(255, 200, 120);      // 0..=128 tint for Sprite / Text
```

| Function / Method | What it does | Example |
|---|---|---|
| `set_resolution(Res::...)` / `screen_size()` | Switches video mode at runtime or reads `(w, h)` | `set_resolution(Res::Ntsc640x448Progressive)` |
| `set_clear_color(col)` / `Screen::set_dither(bool)` | Sets frame clear color or toggles 16-bit dithering | `Screen::set_dither(false)` |
| `rgb` / `rgba` / `rgba8` / `lerp_color` | Color constructors and fixed-point interpolation | `lerp_color(day, night, t)` |
| `tint_rgb` / `Color::tint_hex` / `Color::NEUTRAL_TINT` | Safe GS `Modulate` tints (`0..=128`) | `.tint(Color::NEUTRAL_TINT)` |
| `RenderTarget::create(w, h)` | Offscreen VRAM target (`.render(\|\| ...)`, `.draw_at(...)`) | Picture-in-picture / minimaps |

---

## 2. Batched 2D Drawing (`Draw::batch`)

Use `Draw::batch` whenever drawing multiple shapes in a frame so all primitives share a single lock:

```rust
Draw::batch(|d| {
    d.rect_gradient(0.0, 0.0, 640.0, 448.0, rgb(12, 20, 42), rgb(24, 42, 78))
     .panel(16.0, 16.0, 260.0, 56.0, rgba(10, 14, 24, 0x68), CYAN)
     .progress_bar(Rect::new(28.0, 46.0, 236.0, 12.0), 0.75, rgb(24, 32, 52), GREEN)
     .line(0.0, 360.0, 640.0, 360.0, GRAY)
     .circle(540.0, 90.0, 24.0, YELLOW, true);
});
```

| Method on `DrawBatch` | What it draws |
|---|---|
| `pixel(x, y, col)` / `line(x0, y0, x1, y1, col)` | Single pixel or 2D line segment |
| `rect(x, y, w, h, col)` / `rect_of(Rect, col)` | Filled rectangle |
| `rect_outline(x, y, w, h, thickness, col)` | Hollow rectangle border |
| `rect_gradient(x, y, w, h, top, bottom)` | Vertically Gouraud-shaded rectangle |
| `panel(x, y, w, h, bg, border)` / `progress_bar(r, ratio, bg, fill)` | UI panel and progress bar |
| `circle(cx, cy, r, col, filled)` / `triangle(...)` / `quad(...)` | Circles, vertex-colored triangles, and `Additive`/`Alpha` quads |

---

## 3. Sprites, Animations, TileMaps & Layers

Drop `.png` or `.bmp` files into `assets/` and `rps2` cooks them into `data.rpak` automatically.

```rust
enable_layers(true); // enables Z-ordered drawing (Layer::Background ..= Layer::Debug)

let hero_tex = load_image("hero.png");
let sheet = SpriteSheet::grid(hero_tex, 32, 32, 4, 2);
let mut anim = SpriteAnim::new(0, 4, 10.0, true);

while next_frame() {
    on_layer(Layer::Actors, || {
        let frame = anim.step(dt());
        Sprite::region(hero_tex, sheet.uv_rect(frame))
            .at(280.0, 200.0)
            .scale(2.0)
            .filter(TexFilter::Nearest) // or TexFilter::Linear
            .flip_x(facing_left)
            .tint(Color::NEUTRAL_TINT)
            .draw();
    });
}
```

| Function / Type | What it does | Example |
|---|---|---|
| `load_image(path)` / `try_load_image(path)` | Loads a cooked image from `data.rpak` into VRAM | `load_image("hero.png")` |
| `Sprite::new(tex)` / `Sprite::region(tex, [u0, v0, u1, v1])` | Fluent sprite builder (`.at`, `.size`, `.scale`, `.tint`, `.filter`, `.flip_x/y`, `.draw`) | `Sprite::new(tex).at(10.0, 10.0).draw()` |
| `SpriteSheet` / `SpriteAnim` | Grid UV slicer and frame-rate-independent animation timer | `anim.step(dt())` |
| `TileMap::new(cols, rows, tw, th, atlas_cols, &tiles)` | Fast batched tilemap rendering via `Draw::tilemap(...)` | `Draw::tilemap(tex, &map, cx, cy, tint)` |
| `draw_nine_slice(tex, x, y, w, h, border)` | Scalable 9-slice UI panels without corner stretching | `draw_nine_slice(ui, 20.0, 20.0, 300.0, 120.0, 8.0)` |
| `draw_billboard_3d(tex, pos, size, tint)` | Camera-facing 2D sprite in 3D space | `draw_billboard_3d(glow, pos, [1.0, 1.0], CYAN)` |
| `enable_layers(true)` / `on_layer(Layer::..., \|\| ...)` | Logical Z-layer sorting across 2D and 3D | `on_layer(Layer::HudFront, \|\| draw_hud())` |

---

## 4. Text & UTF-8 Fonts

RustedPS2 includes a built-in 5×7 font and supports cooked TrueType `.ps2font` atlases (drop any `.ttf`/`.otf` in `assets/`).

```rust
let ui_font = load_font("ui.ttf");

const TITLE: TextStyle = TextStyle::new(CYAN)
    .scale(1.5)
    .align(TextAlign::Center)
    .outline(BLACK);

text!(16, 16, WHITE, "Score: {:05}", score);
text_right!(624.0, 16.0, YELLOW, "{:.1} FPS", fps());
text_styled!(320.0, 48.0, TITLE, "STAGE {} CLEAR!", stage);
```

| Macro / Function | What it does |
|---|---|
| `text!(x, y, col, fmt, ...)` | Left-aligned formatted text (zero heap) |
| `text_center!(cx, y, scale, col, fmt, ...)` | Horizontally centered text |
| `text_right!(rx, y, col, fmt, ...)` | Right-aligned text |
| `text_outline!(x, y, scale, fg, outline, fmt, ...)` | Crisp outlined text |
| `text_styled!(x, y, TextStyle, fmt, ...)` | Reusable style (`.scale`, `.align`, `.outline`, `.font`) |
| `load_font(path)` / `measure_text(f, s, msg)` / `wrap_text_lines(s, max)` | Custom `.ps2font` loading, measurement, and zero-alloc line wrapping |

---

**Next →** **[3D, Lighting & Physics](3d-and-physics.md)** · **Prev ←** **[Basics & Input](basics-and-input.md)** · **[Docs Index](README.md)**
