# RustedPS2 Documentation

Learn how to write native **PlayStation 2** games and apps in pure `#![no_std]` Rust.

## Guides

| Guide | What you will learn |
|---|---|
| **[Getting Started](getting-started.md)** | Install Rust nightly + `rps2`, create a project, configure `#[ps2::main]`, and run in PCSX2 or on a real PS2. |
| **[Programming PS2 in Rust](rust-guide.md)** | Step-by-step Rust tutorials: 60 FPS loop, DualShock 2, 2D sprites & text, 3D & physics, SPU2 audio/music, Memory Card saves, files, and HTTPS. |
| **[API Quick Reference](api-reference.md)** | Concise single-page cheat sheet of `ps2::prelude::*` and all SDK modules. |
| **[Examples Catalog](../examples/README.md)** | 13 complete, runnable PS2 projects (games, media player, chat, HTTPS browser, and hardware demos). |

---

## 5 PlayStation 2 Rules to Keep in Mind

1. **GS alpha is `0..=0x80` (`128`), not `0..=255`.**
   Use `rgb(r, g, b)` (opaque), `rgba(r, g, b, a_0_to_128)`, `rgba8(r, g, b, a_0_to_255)`, or `color.with_alpha_f32(0.5)`.
2. **Sprite & font tint (`Modulate`) uses `128` as `1.0×`.**
   Use `Color::NEUTRAL_TINT` for unmodified textures and `tint_rgb(r, g, b)` / `color.to_tint()` for colored tints.
3. **No heap required (`#![no_std]`).**
   Use fixed stack/static types like `StackStr<N>`, `text!(...)`, and `Entity`.
4. **Keep large buffers off `main()`'s stack.**
   Buffers larger than ~8 KB (HTTP responses, decoders, file readers) should be `static` (or `StaticSlot<T>`), never stack locals.
5. **Respect hardware memory limits.**
   EE RAM: **32 MB** · GS VRAM: **4 MB** (`depth = 16` frees ~1.7 MB) · SPU2 RAM: **2 MB** · IOP RAM: **2 MB**.
