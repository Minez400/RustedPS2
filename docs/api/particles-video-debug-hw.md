# ✨ Partículas, Vídeo IPU, Debug & Hardware (`ps2::particles`, `video`, `debug`, `hw`)

`📥 Importável` (`use ps2::particles::*;` · `use ps2::video::*;` · `use ps2::hw::*;` · `use ps2::raw::*;`) · No prelude: `Debug`, `debug_line!`, `show_debug`

Subsistemas especializados de alta performance e controle fino de hardware: emissor de partículas na **Scratchpad RAM (`0x7000_0000`, 1 ciclo de clock)**, decodificador de vídeo **MPEG1/2 por hardware no chip IPU**, overlay de telemetria/wireframe 3D + Panic Screen, e acesso seguro aos registradores do GS/CPU/Timers/SPU2.

---

## 💡 Quando Usar

- Renderizar explosões, faíscas, fumaça ou neve com zero *cache miss* usando a Scratchpad RAM (`ps2::particles`).
- Reproduzir cutscenes e intros em MPEG1/2 aceleradas por hardware (`ps2::video`).
- Medir FPS, CPU%, VRAM livre, draw calls/triângulos 3D e visualizar colliders AABB em tempo real (`Debug`).
- Ajustar dither do GS, medir microssegundos exatos de funções (`scope_us`) ou submeter pacotes GIF customizados (`ps2::hw` / `ps2::frame`).

---

## 🎯 Exemplo de Uso

```rust
use ps2::prelude::*;
use ps2::hw::timer;

// 1. Liga overlay de debug com o botão Select + wireframe dos colliders 3D
Debug::toggle_on(Btn::Select);
Debug::draw_colliders(true);

while next_frame() {
    // 2. Mede custo exato em microssegundos usando Hardware Timer1
    let ai_us = timer::scope_us(|| {
        update_ai();
    });

    // 3. Adiciona métricas customizadas ao overlay (zero-alloc)
    let stats = Debug::render_stats();
    debug_line!("AI: {} us | Tris: {}", ai_us, stats.triangles);
    Debug::draw_box_3d([0.0, 1.0, 0.0], [0.5, 0.5, 0.5], GREEN);
}
```

---

## 📖 Referência da API

### Partículas na Scratchpad RAM (`ps2::particles`)

A Scratchpad RAM de 16 KB (`0x7000_0000`) comporta `ParticleEmitter<256>` (~12 KB) com latência de 1 ciclo:

| Função / Método | Descrição | Exemplo Rápido |
|---|---|---|
| `unsafe { init_scratchpad_emitter(seed) }` | Inicializa `ParticleEmitter<256>` diretamente em `0x7000_0000` (sem passar pela stack). | `let em = unsafe { init_scratchpad_emitter(0x1234) };` |
| `emitter.emit(count, &ParticleSpawnConfig)` | Emite `count` partículas com velocidade, cor, tamanho e tempo de vida configurados. | `em.emit(16, &cfg);` |
| `emitter.step(dt, gravity)` | Atualiza física e tempo de vida de todas as partículas ativas. | `em.step(dt(), [0.0, 120.0, 0.0]);` |
| `emitter.render_2d(&mut pkt, ui, BlendMode)` | Renderiza partículas em batch com `BlendMode::Additive` ou `Alpha`. | `em.render_2d(&mut pkt, ui, BlendMode::Additive);` |
| `emitter.active_count()` / `emitter.clear()` | Consulta quantidade ativa ou limpa todas as partículas. | `em.clear();` |

### Vídeo Hardware IPU & Containers `.ps2vid` / `.pss` / `.avi` (`ps2::video`)

Decodificação via chip IPU (`0x1000_2000`, DMAC Ch3/Ch4) + demuxers zero-alloc para `.ps2vid`, `.pss` e `.avi` (MJPEG + PCM):

| Tipo / Função | Descrição | Exemplo Rápido |
|---|---|---|
| `VideoPlayer::new(reader)` | Player MPEG1/2 IPU (`play`, `pause`, `stop`, `set_looping`, `update(dt)`, `dimensions`, `fps`, `state`). | `let mut vid = VideoPlayer::new(file)?;` |
| `Ps2VidDemuxer::open(reader)` | Demuxer `.ps2vid` gerado por `rps2 cook-video` (`header`, `next_chunk`, `read_payload`, `rewind`). | `let mut d = Ps2VidDemuxer::open(file)?;` |
| `AviDemuxer::open(reader)` | Demuxer RIFF `.avi` (MJPEG/MPEG-2 + PCM; `hdr.is_too_heavy_for_ps2()` detecta XviD/H.264). | `let mut a = AviDemuxer::open(file)?;` |
| `parse_next_pss_packet(data, start)` | Extrai pacotes PES de vídeo MPEG-2 e áudio de arquivos Sony `.PSS`. | `parse_next_pss_packet(&buf, 0)` |

> **Dica (`.mp4`/`.mkv`/`.webm` → PS2):** Use `rps2 cook-video entrada.mp4 -o saida.ps2vid --fps 24 --size 320x240 --codec mjpeg` (ou `--codec mpeg2` para IPU) para converter vídeos modernos em streams fluidos com áudio PCM 48 kHz sincronizado!

### Telemetria, Wireframe 3D & Panic Screen (`Debug`)

| Função / Macro | Descrição | Exemplo Rápido |
|---|---|---|
| `Debug::toggle_on(btn)` | Alterna overlay nativo (FPS, CPU%, RAM/VRAM livre, draw calls/tris) ao pressionar `btn`. | `Debug::toggle_on(Btn::Select);` |
| `Debug::show(bool)` / `Debug::is_visible()` / `show_debug()` | Controla visibilidade por código ou desenha imediatamente no frame atual. | `Debug::show(true);` |
| `debug_line!("fmt", ...)` | Adiciona linha customizada zero-alloc ao overlay de debug. | `debug_line!("Ents: {}", entity_count());` |
| `Debug::draw_line_3d(a, b, color)` / `draw_box_3d(c, half, color)` | Enfileira linhas e caixas wireframe 3D com clipping homogêneo. | `Debug::draw_line_3d(a, b, RED);` |
| `Debug::draw_colliders(bool)` / `Debug::render_stats()` | Visualiza todos os `Collider`s 3D e lê `RenderStats { draw_calls, triangles, entities_culled, chunks_culled }`. | `let st = Debug::render_stats();` |
| `Debug::trigger_panic(origem, detalhe)` | Exibe a Panic Screen standalone do RustedPS2 e paralisa com segurança. | `Debug::trigger_panic("INIT", "Asset ausente");` |

### Acesso Seguro de Baixo Nível (`ps2::hw`, `ps2::frame`, `ps2::raw`)

| Namespace / Função | Descrição | Exemplo Rápido |
|---|---|---|
| `ps2::hw::gs` | `set_dither(bool)`, `set_bgcolor(Rgba32)`, `crtc_timing(flicker)`, `vram_usage()`. | `ps2::hw::gs::set_dither(false);` |
| `ps2::hw::cpu` | `cop0_count()`, `ee_info()`, `flush_dcache()`. | `let ticks = ps2::hw::cpu::cop0_count();` |
| `ps2::hw::timer` | `start_t1(clk)`, `read_t1_raw()`, `start_t2(clk)`, `read_t2_raw()`, `scope_us(f) -> u64`. | `let us = ps2::hw::timer::scope_us(\|\| work());` |
| `ps2::hw::memory` | `ee_layout()`, `vram_usage()`, `scratchpad_total_bytes()` (`16384`). | `let m = ps2::hw::memory::ee_layout();` |
| `ps2::hw::spu2` | `free_bytes()` — bytes livres na SPU2 RAM. | `let free = ps2::hw::spu2::free_bytes();` |
| `ps2::frame(\|app\| ...)` | Acesso com lock único ao `&mut Ps2App` para rotinas customizadas de `GifPacket` ou `vram_mut()`. | `ps2::frame(\|app\| { ... });` |
| `ps2::raw::*` | Re-exporta todos os crates internos: `hal`, `dma`, `gs`, `vu`, `io`, `tls`, `formats`, `engine`. | `use ps2::raw::gs::GifPacket;` |

---

> 🔗 **Veja também:** [Loop & Boot](loop-and-boot.md) · [Sistema & Arquivos](system-fs-archive.md) · [Arquitetura Interna](../architecture.md) · [Índice da API](README.md)
