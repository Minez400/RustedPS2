# Text & UTF-8 Fonts

`In prelude` · `use ps2::prelude::*;`

VRAM-accelerated text rendering with a built-in 5×7 bitmap font (ASCII + accented glyphs) and cooked TrueType `.ps2font` atlases (full UTF-8 Latin/PT-BR support with a fast 96-entry ASCII LUT).

---

## When to Use

Use `text!`, `text_center!`, `text_right!`, and `text_outline!` for zero-alloc HUDs and menus. Use `TextStyle` + `text_styled!` for declarative, reusable scale, alignment, color, and outline presets.

---

## Example

```rust
use ps2::prelude::*;

const HUD_TITLE: TextStyle = TextStyle::new(CYAN)
    .scale(1.5)
    .align(TextAlign::Center)
    .outline(BLACK);

text!(16, 16, WHITE, "Score: {:05}", 1250);
text_right!(624.0, 16.0, YELLOW, "{:.1} FPS", fps());
text_styled!(320.0, 48.0, HUD_TITLE, "STAGE {} - CLEAR!", 1);
```

---

## API Reference — Macros & Builders

| Macro / Method | Description | Quick Example |
| :--- | :--- | :--- |
| `text!(x, y, color, fmt, ...)` | Left-aligned text (scale `1.0`) | `text!(20, 20, WHITE, "HP: {}", hp)` |
| `text_center!(cx, y, scale, color, fmt, ...)` | Horizontally centered text around `cx` | `text_center!(320.0, 120.0, 2.0, GOLD, "VICTORY!")` |
| `text_right!(rx, y, color, fmt, ...)` | Right-aligned text ending at `rx` | `text_right!(620.0, 18.0, CYAN, "HI {:05}", hi)` |
| `text_right_scaled!(rx, y, scale, color, fmt, ...)` | Right-aligned text with custom scale | `text_right_scaled!(620.0, 18.0, 1.2, WHITE, "60 FPS")` |
| `text_outline!(x, y, scale, fg, outline, fmt, ...)` | Crisp outlined text in a single texture setup | `text_outline!(24.0, 24.0, 1.5, WHITE, BLACK, "SCORE")` |
| `text_styled!(x, y, style: TextStyle, fmt, ...)` | Renders using a full `TextStyle` | `text_styled!(320.0, 60.0, HUD_TITLE, "DINO")` |
| `TextStyle::new(color)` | Starts a `const fn` text style | `TextStyle::new(WHITE)` |
| `.scale(f32)` / `.align(TextAlign)` / `.outline(Rgba32)` | Configures scale, alignment (`Left`/`Center`/`Right`), and outline | `.scale(1.4).outline(BLACK)` |
| `.font(FontHandle)` | Selects a custom `.ps2font` in the style | `.font(my_font)` |

---

## API Reference — Custom Fonts & Layout

| Function / Method | Description | Quick Example |
| :--- | :--- | :--- |
| `load_font(name: &str) -> FontHandle` | Loads a cooked `.ps2font` from `data.rpak` | `load_font("ui_font.ps2font")` |
| `measure_text(font, scale, msg) -> (f32, f32)` | Measures string width and height in pixels | `let (w, h) = measure_text(f, 1.0, "Menu");` |
| `wrap_text_lines(text, max_chars)` | Wraps long text into lines with zero heap allocation | `wrap_text_lines(desc, 42)` |
| `set_text_filter(TexFilter::Nearest \| Linear)` | Selects crisp (`Nearest`) or smooth (`Linear`) filtering | `set_text_filter(TexFilter::Nearest)` |
