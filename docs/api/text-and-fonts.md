# 🔤 Texto & Fontes PT-BR

`🌍 No prelude` · `use ps2::prelude::*;`

Renderização de texto acelerada na VRAM com fonte bitmap 5×7 integrada (ASCII + acentos) e fontes TrueType cozinhadas em `.ps2font` (UTF-8 completo PT-BR com LUT ASCII rápida de 96 entradas).

---

## 💡 Quando Usar

Use `text!`, `text_center!`, `text_right!` e `text_outline!` para HUDs e menus rápidos com zero alocação de heap. Use `TextStyle` + `text_styled!` quando quiser configurar escala, alinhamento, cor e contorno de forma declarativa e reutilizável.

---

## 🎯 Exemplo de Uso

```rust
use ps2::prelude::*;

const HUD_TITLE: TextStyle = TextStyle::new(CYAN)
    .scale(1.5)
    .align(TextAlign::Center)
    .outline(BLACK);

text!(16, 16, WHITE, "Pontos: {:05}", 1250);
text_right!(624.0, 16.0, YELLOW, "{:.1} FPS", fps());
text_styled!(320.0, 48.0, HUD_TITLE, "FASE {} - CONCLUIDA!", 1);
```

---

## 📖 Referência da API — Macros & Builders

| Macro / Método | Descrição | Exemplo Rápido |
| :--- | :--- | :--- |
| `text!(x, y, color, fmt, ...)` | Desenha texto alinhado à esquerda (escala `1.0`) | `text!(20, 20, WHITE, "HP: {}", hp)` |
| `text_center!(cx, y, scale, color, fmt, ...)` | Desenha texto centralizado em `cx` com escala | `text_center!(320.0, 120.0, 2.0, GOLD, "VITORIA!")` |
| `text_right!(rx, y, color, fmt, ...)` | Alinha a borda direita do texto em `rx` | `text_right!(620.0, 18.0, CYAN, "HI {:05}", hi)` |
| `text_right_scaled!(rx, y, scale, color, fmt, ...)` | Alinhado à direita com escala customizada | `text_right_scaled!(620.0, 18.0, 1.2, WHITE, "60 FPS")` |
| `text_outline!(x, y, scale, fg, outline, fmt, ...)` | Texto com contorno nítido em 1 único setup de textura | `text_outline!(24.0, 24.0, 1.5, WHITE, BLACK, "SCORE")` |
| `text_styled!(x, y, style: TextStyle, fmt, ...)` | Desenha usando um `TextStyle` completo | `text_styled!(320.0, 60.0, HUD_TITLE, "DINO")` |
| `TextStyle::new(color)` | Inicia estilo de texto (`const fn`) | `TextStyle::new(WHITE)` |
| `.scale(f32)` / `.align(TextAlign)` / `.outline(Rgba32)` | Configura escala, alinhamento (`Left`/`Center`/`Right`) e contorno | `.scale(1.4).outline(BLACK)` |
| `.font(FontHandle)` | Seleciona fonte `.ps2font` customizada no estilo | `.font(my_font)` |

---

## 📖 Referência da API — Fontes Customizadas & Layout

| Função / Método | Descrição | Exemplo Rápido |
| :--- | :--- | :--- |
| `load_font(name: &str) -> FontHandle` | Carrega fonte `.ps2font` cozinhada do `data.rpak` | `load_font("ui_ptbr.ps2font")` |
| `measure_text(font, scale, msg) -> (f32, f32)` | Mede largura e altura em pixels da string | `let (w, h) = measure_text(f, 1.0, "Menu");` |
| `wrap_text_lines(text, max_chars)` | Quebra texto longo em linhas sem alocação de heap | `wrap_text_lines(desc, 42)` |
| `set_text_filter(TexFilter::Nearest \| Linear)` | Escolhe filtragem pixelada (`Nearest`) ou suave (`Linear`) | `set_text_filter(TexFilter::Nearest)` |
