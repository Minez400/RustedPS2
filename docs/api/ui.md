# Console UI (`ps2::ui`)

`In prelude` (`use ps2::prelude::*;`) · Also available via `use ps2::ui::*;`

Zero-allocation interactive menus built specifically for **DualShock 2** navigation (D-Pad + left analog stick with auto-repeat, automatic scrolling, customizable themes, actions, toggles, sliders, and selectors).

---

## When to Use

- Title screens, pause menus, settings panels (audio, video, controls), and stage selectors.
- Any controller-driven menu without hand-rolling cursor state, debounce, or scrolling logic.

---

## Example

```rust
use ps2::prelude::*;

let mut menu = UiMenu::new([
    UiItem::toggle("GS Fog", true),
    UiItem::slider("Volume", 80, 0, 100, 5),
    UiItem::selector("Shadows", 0, &["ALPHA", "DARKEN", "OFF"]),
    UiItem::action("Save to Memory Card"),
])
.with_max_visible(6)
.with_theme(UiTheme::DEFAULT);

while next_frame() {
    match menu.update_p0() {
        UiEvent::Moved(_) => Synth::play(SynthPreset::Click),
        UiEvent::Changed { index, value } => {
            if index == 1 {
                Synth::set_volume(value as f32 / 100.0);
            }
        }
        UiEvent::Activated(3) => { /* run "Save" action */ }
        UiEvent::Cancelled => { /* close menu (Circle / Triangle) */ }
        UiEvent::None => {}
    }

    menu.draw(140.0, 90.0, 360.0);
}
```

---

## API Reference

### `UiMenu<const N: usize>`

| Method | Description | Quick Example |
|---|---|---|
| `UiMenu::new(items)` | Creates a static menu from `[UiItem; N]` using `UiTheme::DEFAULT`. | `UiMenu::new([UiItem::action("Play")])` |
| `.with_max_visible(n)` | Caps visible rows and enables automatic scrolling. | `.with_max_visible(5)` |
| `.with_theme(theme)` / `.set_theme(theme)` | Applies a `UiTheme` palette at construction or runtime. | `menu.set_theme(custom_theme);` |
| `.update_p0() -> UiEvent` | Polls controller 0 using the current frame's `dt()`. | `let ev = menu.update_p0();` |
| `.update(port, dt) -> UiEvent` | Polls controller `port` (`0` or `1`) with explicit `dt`. | `let ev = menu.update(1, dt());` |
| `.draw(x, y, width)` | Renders panel, borders, selection highlight, and slider bars. | `menu.draw(140.0, 90.0, 360.0);` |
| `.selected() -> usize` / `.set_selected(idx)` | Reads or moves the focused item index. | `menu.set_selected(0);` |
| `.set_toggle(idx, bool)` / `.set_slider(idx, i32)` / `.set_selector(idx, usize)` | Synchronizes item values from code (e.g. after loading a save). | `menu.set_slider(1, 75);` |
| `.item(idx) -> Option<&UiItem>` / `.value_i32(idx) -> i32` | Inspects an item or reads its integer value (`0`/`1` for toggles). | `let vol = menu.value_i32(1);` |

### `UiItem`, `UiEvent` & `UiTheme`

| Type / Constructor | Description | Quick Example |
|---|---|---|
| `UiItem::action(label)` | Action row emitting `UiEvent::Activated(idx)` on `Cross`/`Start`. | `UiItem::action("Start")` |
| `UiItem::toggle(label, initial)` | Boolean ON/OFF switch toggled with `Left`/`Right`/`Cross`. | `UiItem::toggle("Sound", true)` |
| `UiItem::slider(label, val, min, max, step)` | Stepped numeric slider with visual fill bar. | `UiItem::slider("FOV", 60, 45, 90, 5)` |
| `UiItem::selector(label, initial_idx, options)` | Cyclic option picker over `&[&str]`. | `UiItem::selector("Difficulty", 1, &["E", "M", "H"])` |
| `UiEvent` | Variants: `None`, `Moved(usize)`, `Changed { index, value }`, `Activated(usize)`, `Cancelled`. | `match menu.update_p0() { ... }` |
| `UiTheme` | Colors (`panel_bg`, `panel_border`, `row_bg`, `row_selected_bg`, `text_color`, `accent_color`, `highlight_color`, `bar_bg`) and `row_height`. | `let mut t = UiTheme::DEFAULT; t.row_height = 32.0;` |

---

> **See also:** [Controllers & Input](pads-and-input.md) · [Text & Fonts](text-and-fonts.md) · [2D Drawing](draw-2d.md) · [API Index](README.md)
