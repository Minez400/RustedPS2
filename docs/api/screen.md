# 📺 Tela, Resoluções & Cor (`ps2::screen`)

`🌍 Parcialmente no prelude` · `use ps2::screen::*;`

Controle de modos de vídeo do Graphics Synthesizer (22 resoluções), gerenciamento de cores no espaço GS (`0..=0x80`), alvos offscreen (`RenderTarget`) e alocação de VRAM.

---

## 💡 Quando Usar

Use `Screen`, `Res` e `Color`/`Rgba32` para trocar resoluções em runtime, controlar dithering em 16-bit, converter cores corretamente para o modo `Modulate` do GS (`to_tint()` / `tint_rgb()`) e renderizar efeitos Picture-in-Picture ou pós-processamento com `RenderTarget`.

---

## 🎯 Exemplo de Uso

```rust
use ps2::prelude::*;
use ps2::screen::{Screen, RenderTarget};

Screen::set_dither(false); // cores chapadas limpas em 16-bit
set_resolution(Res::Ntsc640x448Progressive);

let bg = Color::from_hex_rgb(0x141824);
let ink = rgb(220, 235, 255).to_tint(); // 0..=128 para Sprite/Texto
let fade = CYAN.with_alpha_f32(0.5);    // alpha 0x40 (50% no GS)
```

---

## 📖 Referência da API — Tela & Resoluções

| Função / Método | Descrição | Exemplo Rápido |
| :--- | :--- | :--- |
| `Screen::clear(color: Rgba32)` | Limpa o framebuffer atual com `color` | `Screen::clear(BLACK)` |
| `Screen::set_dither(enabled: bool)` | Ativa/desativa dithering 4×4 do GS (útil em `depth = 16`) | `Screen::set_dither(false)` |
| `set_clear_color(color: Rgba32)` | Define a cor automática de limpeza de cada `next_frame()` | `set_clear_color(rgb(10, 18, 40))` |
| `set_resolution(res: Res)` | Reconfigura CRTC + Framebuffers + Z-Buffer em runtime | `set_resolution(Res::Ntsc640x448Progressive)` |
| `resolution() -> Res` | Retorna o modo de vídeo ativo (`Res`) | `resolution()` |
| `resolution_name() -> &'static str` | Nome legível da resolução atual (ex.: `"640x448p"`) | `resolution_name()` |
| `screen_size() -> (u16, u16)` | Largura e altura atuais em pixels `(w, h)` | `let (sw, sh) = screen_size();` |

### Resoluções Curadas (`Res`)
`Ntsc320x224`, `Ntsc320x240`, `Ntsc512x448`, `Ntsc640x224`, `Ntsc640x448`, `Ntsc640x448Progressive` (`480p`), `Pal320x256`, `Pal640x512`, `Pal640x512Progressive`, `Dtv720p` (`1280x720p`), `Dtv1080i` (`1920x1080i`), `Vga640x480`, `Svga800x600`, `Xga1024x768`, entre outros.

---

## 📖 Referência da API — Cores (`Rgba32` & `Color`)

| Função / Método | Descrição | Exemplo Rápido |
| :--- | :--- | :--- |
| `rgb(r, g, b) -> Rgba32` | Cor opaca (`a = 0x80`) para primitivas 2D/3D | `rgb(83, 83, 83)` |
| `rgba(r, g, b, a) -> Rgba32` | Cor com alpha GS explícito (`0..=0x80`) | `rgba(20, 24, 36, 0x60)` |
| `tint_rgb(r, g, b) -> Rgba32` | Converte sRGB `0..=255` para tint GS `Modulate` (`0..=128`) | `tint_rgb(83, 83, 83)` |
| `Color::from_hex_rgb(hex: u32) -> Rgba32` | Cria cor opaca a partir de `0xRRGGBB` | `Color::from_hex_rgb(0xF7F7F7)` |
| `Color::tint_hex(hex: u32) -> Rgba32` | Cria tint `Modulate` a partir de `0xRRGGBB` | `Color::tint_hex(0xE8EAED)` |
| `Color::NEUTRAL_TINT` | Tint `1.0×` (`128, 128, 128, 0x80`) sem alteração de cor | `Sprite::new(tex).tint(Color::NEUTRAL_TINT)` |
| `lerp_color(a, b, t: f32) -> Rgba32` | Interpolação linear em ponto fixo entre duas cores | `lerp_color(day, night, blend)` |
| `col.with_alpha(a: u8) -> Rgba32` | Altera o canal alpha GS (`0..=0x80`) | `WHITE.with_alpha(0x40)` |
| `col.with_alpha_f32(a: f32) -> Rgba32` | Altera opacidade normalizada (`0.0..=1.0`) | `CYAN.with_alpha_f32(0.75)` |
| `col.scale_rgb(factor: f32) -> Rgba32` | Multiplica canais RGB por `factor` | `col.scale_rgb(0.8)` |
| `col.brighten(delta: f32) -> Rgba32` | Clareia (`> 0`) ou escurece (`< 0`) | `col.brighten(0.25)` |
| `col.to_tint() -> Rgba32` | Converte `Rgba32` `0..=255` para tint `Modulate` `0..=128` | `rgb(255, 200, 80).to_tint()` |

---

## 📖 Referência da API — `RenderTarget` (Offscreen / PIP)

| Método | Descrição | Exemplo Rápido |
| :--- | :--- | :--- |
| `RenderTarget::create(w: u16, h: u16) -> Option<Self>` | Aloca um framebuffer offscreen na VRAM do GS | `RenderTarget::create(160, 112)` |
| `rt.render(\|\| { ... })` | Executa desenho 2D/3D redirecionado para a textura do `rt` | `rt.render(\|\| draw_scene())` |
| `rt.draw_at(x, y, w, h)` | Desenha o conteúdo capturado do `rt` na tela principal | `rt.draw_at(460.0, 20.0, 160.0, 112.0)` |
| `rt.texture() -> TextureHandle` | Obtém o `TextureHandle` para usar com `Sprite` ou `Material` | `rt.texture()` |
