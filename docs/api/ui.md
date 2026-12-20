# 🧭 UI de Console (`ps2::ui`)

`🌍 No prelude` (`use ps2::prelude::*;`) · Também disponível em `use ps2::ui::*;`

Menus interativos zero-allocation desenhados especificamente para o **DualShock 2** (D-Pad + analógico esquerdo com *auto-repeat*, rolagem automática, temas personalizáveis, ações, toggles, sliders e seletores).

---

## 💡 Quando Usar

- Menus de título, pausa, configurações (áudio, vídeo, controles) e seleção de fases.
- Qualquer interface navegável por controle sem precisar gerenciar estado de cursor, debounce ou rolagem manualmente.

---

## 🎯 Exemplo de Uso

```rust
use ps2::prelude::*;

let mut menu = UiMenu::new([
    UiItem::toggle("Fog GS", true),
    UiItem::slider("Volume", 80, 0, 100, 5),
    UiItem::selector("Sombras", 0, &["ALPHA", "DARKEN", "OFF"]),
    UiItem::action("Salvar no Memory Card"),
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
        UiEvent::Activated(3) => { /* executa ação "Salvar" */ }
        UiEvent::Cancelled => { /* fecha menu (Circle / Triangle) */ }
        UiEvent::None => {}
    }

    menu.draw(140.0, 90.0, 360.0);
}
```

---

## 📖 Referência da API

### `UiMenu<const N: usize>`

| Método | Descrição | Exemplo Rápido |
|---|---|---|
| `UiMenu::new(items)` | Cria menu estático com array fixo `[UiItem; N]` e tema `UiTheme::DEFAULT`. | `UiMenu::new([UiItem::action("Jogar")])` |
| `.with_max_visible(n)` | Limita linhas visíveis simultâneas ativando rolagem automática. | `.with_max_visible(5)` |
| `.with_theme(theme)` / `.set_theme(theme)` | Aplica paleta `UiTheme` na construção ou em tempo real. | `menu.set_theme(custom_theme);` |
| `.update_p0() -> UiEvent` | Atualiza navegação usando o controle 0 e o `dt()` do frame atual. | `let ev = menu.update_p0();` |
| `.update(port, dt) -> UiEvent` | Atualiza navegação usando controle `port` (`0` ou `1`) e `dt` explícito. | `let ev = menu.update(1, dt());` |
| `.draw(x, y, width)` | Renderiza painel, bordas, destaque do item selecionado e barras de slider. | `menu.draw(140.0, 90.0, 360.0);` |
| `.selected() -> usize` / `.set_selected(idx)` | Lê ou move o índice do item atualmente focado. | `menu.set_selected(0);` |
| `.set_toggle(idx, bool)` / `.set_slider(idx, i32)` / `.set_selector(idx, usize)` | Sincroniza valores dos itens via código (ex.: ao carregar save). | `menu.set_slider(1, 75);` |
| `.item(idx) -> Option<&UiItem>` / `.value_i32(idx) -> i32` | Consulta um item ou lê seu valor inteiro atual (`0`/`1` para toggle). | `let vol = menu.value_i32(1);` |

### `UiItem`, `UiEvent` & `UiTheme`

| Tipo / Construtor | Descrição | Exemplo Rápido |
|---|---|---|
| `UiItem::action(label)` | Botão simples que dispara `UiEvent::Activated(idx)` ao apertar `Cross`/`Start`. | `UiItem::action("Iniciar")` |
| `UiItem::toggle(label, initial)` | Chave booleana ON/OFF alternável com `Left`/`Right`/`Cross`. | `UiItem::toggle("Som", true)` |
| `UiItem::slider(label, val, min, max, step)` | Barra numérica ajustável com passo fixo e barra de progresso visual. | `UiItem::slider("FOV", 60, 45, 90, 5)` |
| `UiItem::selector(label, initial_idx, options)` | Lista cíclica de opções `&[&str]`. | `UiItem::selector("Dificuldade", 1, &["F", "M", "D"])` |
| `UiEvent` | Variantes: `None`, `Moved(usize)`, `Changed { index, value }`, `Activated(usize)`, `Cancelled`. | `match menu.update_p0() { ... }` |
| `UiTheme` | Cores (`panel_bg`, `panel_border`, `row_bg`, `row_selected_bg`, `text_color`, `accent_color`, `highlight_color`, `bar_bg`) e `row_height`. | `let mut t = UiTheme::DEFAULT; t.row_height = 32.0;` |

---

> 🔗 **Veja também:** [Controles & Input](pads-and-input.md) · [Texto & Fontes](text-and-fonts.md) · [Desenho 2D](draw-2d.md) · [Índice da API](README.md)
