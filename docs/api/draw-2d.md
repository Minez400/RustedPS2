# 🖌️ Desenho 2D, Sprites, TileMaps & Imagens (`ps2::draw`)

`🌍 Parcialmente no prelude` · `use ps2::draw::*;`

Renderização 2D acelerada pelo Graphics Synthesizer com lock único (`Draw::batch`), builder fluente de sprites (`Sprite`), folhas animadas (`SpriteSheet`/`SpriteAnim`), mapas de tiles (`TileMap`), camadas (`Layer`) e decodificação de imagens em runtime.

---

## 💡 Quando Usar

Use `Draw::batch` sempre que desenhar múltiplos retângulos, linhas, círculos, painéis ou sprites no mesmo frame (elimina contenção de `DI`/`EI` por primitiva). Use `Sprite` para atlas e `load_image` para texturas cozinhadas no `data.rpak`.

---

## 🎯 Exemplo de Uso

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

## 📖 Referência da API — `Draw` e `DrawBatch`

Todos os métodos abaixo existem tanto em `Draw::*` quanto em `Draw::batch(|d| d.*)` (encadeáveis):

| Método / Assinatura | Descrição | Exemplo Rápido |
| :--- | :--- | :--- |
| `Draw::batch(f: FnOnce(&mut DrawBatch) -> R) -> R` | Abre um lote 2D sob um único lock de runtime | `Draw::batch(\|d\| { d.rect(...); })` |
| `d.pixel(x, y, color)` | Desenha um pixel 2D | `d.pixel(10.0, 10.0, WHITE)` |
| `d.line(x0, y0, x1, y1, color)` | Linha 2D entre dois pontos | `d.line(0.0, 340.0, 640.0, 340.0, GRAY)` |
| `d.rect(x, y, w, h, color)` | Retângulo preenchido | `d.rect(20.0, 20.0, 100.0, 24.0, CYAN)` |
| `d.rect_of(r: Rect, color)` | Retângulo preenchido a partir de `Rect` | `d.rect_of(card, WHITE)` |
| `d.rect_outline(x, y, w, h, thickness, color)` | Borda retangular com espessura configurável | `d.rect_outline(10.0, 10.0, 200.0, 80.0, 2.0, CYAN)` |
| `d.rect_gradient(x, y, w, h, top, bottom)` | Retângulo com gradiente vertical suave | `d.rect_gradient(0.0, 0.0, 640.0, 224.0, c1, c2)` |
| `d.panel(x, y, w, h, bg, border)` | Painel UI com fundo e moldura 1px | `d.panel(16.0, 16.0, 240.0, 60.0, bg, CYAN)` |
| `d.panel_of(r: Rect, bg, border)` | Painel UI a partir de `Rect` | `d.panel_of(box_r, bg, border)` |
| `d.progress_bar(r: Rect, ratio, bg, fill)` | Barra de progresso (`ratio` em `0.0..=1.0`) | `d.progress_bar(bar, 0.75, GRAY, GREEN)` |
| `d.circle(cx, cy, radius, color, filled)` | Círculo 2D otimizado (seno/cosseno incremental) | `d.circle(320.0, 224.0, 20.0, RED, true)` |
| `d.triangle(p0, p1, p2, colors, blend)` | Triângulo 2D com cores por vértice e `BlendMode` | `d.triangle(a, b, c, [RED; 3], BlendMode::Alpha)` |
| `d.quad(corners, colors, blend)` | Quad arbitrário 4 pontas (ótimo para partículas `Additive`) | `d.quad(q, [col; 4], BlendMode::Additive)` |
| `d.sprite(tex, x, y)` / `d.sprite_ex(tex, params)` | Desenha textura/região dentro do mesmo batch | `d.sprite_ex(atlas, params)` |

---

## 📖 Referência da API — `Sprite`, Imagens & Camadas

| Função / Método | Descrição | Exemplo Rápido |
| :--- | :--- | :--- |
| `load_image(name: &str) -> TextureHandle` | Carrega imagem do `data.rpak` para VRAM (`TextureHandle::INVALID` se falhar) | `load_image("hero.png")` |
| `try_load_image(name: &str) -> Result<TextureHandle, TextureError>` | Versão falível para fallback limpo | `try_load_image("bg.png")` |
| `Sprite::new(tex)` / `Sprite::region(tex, [u0, v0, u1, v1])` | Inicia builder de sprite inteiro ou recorte UV | `Sprite::region(atlas, [0, 0, 32, 32])` |
| `.at(x, y)` / `.size(w, h)` / `.scale(s)` | Posição, tamanho explícito ou escala uniforme | `.at(100.0, 80.0).scale(2.0)` |
| `.tint(color)` / `.flip_x(bool)` / `.flip_y(bool)` / `.draw()` | Tinta GS `Modulate`, espelhamento e envio ao GS | `.tint(tint_rgb(255, 180, 100)).draw()` |
| `draw_nine_slice(tex, x, y, w, h, border)` | Painel escalável 9-slice sem distorcer cantos | `draw_nine_slice(ui_tex, 20.0, 20.0, 300.0, 120.0, 8.0)` |
| `draw_billboard_3d(tex, pos, size, tint)` | Sprite 2D projetado no espaço 3D sempre olhando para a câmera | `draw_billboard_3d(glow, pos, [1.0, 1.0], CYAN)` |
| `on_layer(id: u8, \|\| { ... })` | Agrupa desenhos em camadas ordenáveis por Z lógico | `on_layer(1, \|\| draw_hud())` |
| `TileMap` / `SpriteSheet` / `SpriteAnim` | Renderização de grids de tiles e animação baseada em frames | `ps2::draw::TileMap` |
