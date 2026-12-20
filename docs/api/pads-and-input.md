# 🎮 Controles & Input (`ps2::pads` & `ps2::input`)

`🌍 No prelude` (`pad`, `Btn`, `PadHandle`) · Multitap & USB HID: `use ps2::pads::*;` · `use ps2::input::{UsbKeyboard, UsbMouse};`

Leitura unificada do **DualShock 2** (botões digitais, sensibilidade à pressão analógica exclusiva do PS2, sticks com zona morta radial e motores de vibração temporizados), além de **Multitap** (até 8 jogadores) e **Teclado/Mouse USB**.

---

## 💡 Quando Usar

- Ler botões, bordas de clique (`just_pressed`/`just_released`), analógicos e pressão no DualShock 2.
- Acionar feedback tátil com `rumble` ou pulsos temporizados (`rumble_pulse`) sem gerenciar timers.
- Suportar multiplayer local com Multitap (`ps2::pads`) ou entrada de texto/cursor com teclado e mouse USB (`ps2::input`).

---

## 🎯 Exemplo de Uso

```rust
use ps2::prelude::*;

let p0 = pad(0);

// Movimentação combinando D-Pad + analógico esquerdo
let mv = p0.move_vec2();
player_pos.x += mv.x * speed * dt();
player_pos.z += mv.y * speed * dt();

// Ações por borda de clique
if p0.just_pressed(Btn::Cross) {
    jump();
    p0.rumble_pulse(true, 140, 0.12); // vibra por 120 ms e desliga sozinho
}

// Aceleração proporcional usando sensibilidade à pressão do DualShock 2
let throttle = p0.pressure_f32(Btn::R2); // 0.0 ..= 1.0

// Navegação de menu (D-Pad + analógico em um único lock)
if p0.nav_just_pressed(Btn::Up) {
    selected = selected.saturating_sub(1);
}
```

---

## 📖 Referência da API

### Botões (`Btn`)

`Cross`, `Circle`, `Square`, `Triangle`, `Up`, `Down`, `Left`, `Right`, `Start`, `Select`, `L1`, `R1`, `L2`, `R2`, `L3`, `R3`.

### DualShock 2 (`pad(port: usize) -> PadHandle`)

| Método | Retorno | Descrição |
|---|---|---|
| `pad(port).is_connected()` | `bool` | Verifica se há controle conectado na porta (`0` ou `1`). |
| `.down(btn)` | `bool` | `true` enquanto o botão estiver pressionado. |
| `.just_pressed(btn)` / `.just_released(btn)` | `bool` | `true` apenas no frame de borda de subida ou descida. |
| `.any_down(&[Btn])` / `.any_pressed(&[Btn])` | `bool` | Testa se qualquer botão da lista está pressionado ou foi recém-pressionado. |
| `.nav_just_pressed(btn)` / `.analog_dir_just_pressed(btn)` | `bool` | `nav_just_pressed` combina D-Pad + analógico esquerdo em um único lock para menus. |
| `.left_stick()` / `.right_stick()` | `[f32; 2]` | Eixos normalizados `[-1.0 ..= +1.0]` (`stick_x()`, `stick_y()`). |
| `.left_stick_deadzone(dz)` / `.right_stick_deadzone(dz)` | `[f32; 2]` | Analógico com zona morta linear aplicada. |
| `.left_stick_radial()` / `.right_stick_radial()` | `[f32; 2]` | Zona morta radial suave sem "pulo" nas diagonais. |
| `.dpad_axis()` / `.move_axis()` / `.move_2d()` | `[f32; 2]` | Combina D-Pad + analógico esquerdo pronto para movimentação. |
| `.left_stick_vec2()` / `.right_stick_vec2()` / `.move_vec2()` | `Vec2` | Versões que já retornam `Vec2` para aritmética vetorial direta. |
| `.axis_buttons(neg, pos)` | `f32` (`-1..+1`) | Combina dois botões opostos (ex.: `L1`/`R1`) em um eixo contínuo. |
| `.pressure_u8(btn)` / `.pressure_f32(btn)` | `u8` / `f32` | Sensibilidade à pressão analógica exclusiva do DualShock 2 (`0..=255` / `0.0..=1.0`). |
| `.rumble(small, large)` | `()` | Liga/desliga motor pequeno (`bool`) e intensidade do motor grande (`0..=255`). |
| `.rumble_pulse(small, large, secs)` | `()` | Dispara vibração temporizada que desliga automaticamente após `secs` segundos. |

### Multitap & Periféricos USB (`ps2::pads` & `ps2::input`)

| Função / Tipo | Descrição | Exemplo Rápido |
|---|---|---|
| `open_multitap(port)` / `has_multitap(port)` / `close_multitap(port)` | Habilita e consulta Multitap nas portas `0`/`1` (até 8 controles). | `let _ = ps2::pads::open_multitap(0);` |
| `UsbKeyboard::open()` | Abre teclado USB HID (`read_char() -> Option<u8>`, `read_raw() -> Option<KbdRawKey>`). | `if let Some(ch) = kbd.read_char() {}` |
| `UsbMouse::init()` | Inicializa mouse USB HID (`read() -> Option<MouseData>`, `set_read_mode(mode)`). | `if let Some(m) = UsbMouse::read() {}` |

---

> 🔗 **Veja também:** [UI de Console](ui.md) · [Matemática (`analog_curve`)](math.md) · [Loop & Boot](loop-and-boot.md) · [Índice da API](README.md)
