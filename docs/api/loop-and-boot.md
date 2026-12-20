# ⏱️ Boot, Loop Principal & Telemetria

`🌍 No prelude` · `use ps2::prelude::*;`

Configuração de inicialização da aplicação via macro `#[ps2::main(...)]`, controle de frame/tempo, telemetria de memória EE/VRAM/SPU2 e formatação zero-allocation na stack.

---

## 💡 Quando Usar

Use estas funções em todo projeto RustedPS2 para configurar o vídeo/áudio no boot, controlar o loop de 60 FPS (`while next_frame()`), medir `dt()`/`fps()`, monitorar uso de memória em tempo real e formatar strings sem alocação de heap (`StackStr`).

---

## 🎯 Exemplo de Uso

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(
    resolution = "640x448p",
    depth = 16,
    clear_color = 0x0A1228,
    audio = true,
    boot_logo = true,
    debug_toggle = "select"
)]
fn main() {
    while next_frame() {
        let delta = dt();
        let m = memory_stats();
        let tempo = fmt_time_mmss(elapsed_secs());

        text!(16, 16, WHITE, "Tempo: {} | {:.1} FPS ({:.2} ms)", tempo.as_str(), fps(), frame_time_ms());
        text!(16, 34, CYAN, "EE Livre: {} KB | VRAM Livre: {} KB", m.ee_free_kb(), m.vram_free_kb());
        let _ = delta;
    }
}
```

---

## 📖 Atributos de `#[ps2::main(...)]`

| Atributo | Valores Aceitos | Padrão | Descrição |
| :--- | :--- | :--- | :--- |
| `resolution` | `"320x224"`, `"640x448"`, `"640x448p"`, `"640x512"`, `"1280x720p"`, etc. | `"640x448"` | Define o modo de vídeo inicial no GS. |
| `depth` | `16` ou `32` | `32` | Profundidade do framebuffer (`16` libera ~1,7 MB extras de VRAM). |
| `clear_color` | Hex `0xRRGGBB` | `0x000000` | Cor de limpeza inicial da tela. |
| `audio` | `true` / `false` | `false` | Carrega `rom0:LIBSD` + `rps2-audio.irx` e inicializa o `Synth` SPU2. |
| `boot_logo` | `true` / `false` | `true` | Exibe ou pula a logo de boot do RustedPS2 (`rustedps2.ini`). |
| `flicker_filter` | `true` / `false` | `false` | Filtro vertical suave em modos entrelaçados (`448i`/`512i`). |
| `debug_toggle` | `"select"`, `"start"`, `"l3"`, `"r3"` | Nenhum | Botão que liga/desliga o overlay de telemetria (`Debug`). |

---

## 📖 Referência da API

| Função / Tipo | Descrição | Exemplo Rápido |
| :--- | :--- | :--- |
| `next_frame() -> bool` | Apresenta o frame anterior (VSync + swap), atualiza pads/synth e inicia o próximo frame | `while next_frame() { ... }` |
| `dt() -> f32` | Tempo decorrido desde o último frame em segundos (clamp seguro) | `x += vel * dt();` |
| `fps() -> f32` | Taxa média de quadros por segundo (janela suavizada) | `fps()` |
| `frame_time_ms() -> f32` | Duração do último frame em milissegundos (`16.67` = 60 FPS) | `frame_time_ms()` |
| `elapsed_secs() -> f32` | Tempo total em segundos desde o início do programa | `sin(elapsed_secs())` |
| `frame_count() -> u64` | Contador monotônico de frames renderizados | `frame_count()` |
| `free_ram_kb() -> usize` | Memória EE RAM livre estimada em KB (de 32 MB) | `free_ram_kb()` |
| `free_vram_kb() -> usize` | Memória GS VRAM livre em KB (de 4096 KB) | `free_vram_kb()` |
| `memory_stats() -> MemoryStats` | Snapshot completo (`ee_free_kb()`, `vram_free_kb()`, `spu2_free_kb()`, `ee_static_bytes`) | `let m = memory_stats();` |
| `StackStr<N>` | String fixa zero-alloc na stack (`new()`, `clear()`, `as_str()`, `core::fmt::Write`) | `let mut s = StackStr::<64>::new();` |
| `fmt_time_mmss(secs: f32) -> StackStr<16>` | Formata segundos como `"MM:SS"` sem heap | `fmt_time_mmss(95.0)` |
| `fmt_time_tenths(secs: f32) -> StackStr<16>` | Formata segundos como `"MM:SS.d"` (décimos) | `fmt_time_tenths(42.3)` |
