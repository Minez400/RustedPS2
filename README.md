# RustedPS2

<div align="center">

SDK completo e modular em **Rust puro (`#![no_std]`)** para desenvolvimento de jogos, aplicativos e navegadores nativos no **PlayStation 2** (Emotion Engine MIPS R5900, VU0/VU1, Graphics Synthesizer, SPU2 e IOP).

[Documentação](docs/README.md) • [Primeiros Passos](docs/getting-started.md) • [Arquitetura](docs/architecture.md) • [Referência de APIs](docs/README.md#referencia-de-apis) • [Cookbook](docs/examples-cookbook.md) • [Exemplos](examples/README.md)

</div>

---

## 🚀 Visão Geral

O **RustedPS2** elimina a fricção do desenvolvimento homebrew clássico de PS2 (sem dependência de C/GCC toolchain em runtime), entregando uma arquitetura modular, segura e rápida em Rust bare-metal:

* 🎨 **Motor 2D & 3D Acelerado (GS + VU1)**: Primitivas 2D em lote (`Draw::batch`), `Sprite`, `TileMap`, `RenderTarget` offscreen, fontes UTF-8 PT-BR (`.ps2font`), 22 modos de vídeo (`240p` até `1080i` / `XGA`), primitivas e malhas `.ps2mesh`, Fog GS, 4 luzes dinâmicas (`LightSlot`/`LightSystem`), `FollowCamera`, física AABB e assembler VU1 (`VuProgramBuilder`).
* ⚡ **Performance Real no R5900 & IOP**: Matemática `ps2-vu` com instruções nativas COP1 (`sqrt.s`/`abs.s`/`rsqrt`), envio assíncrono double-buffered UCAB de GIF DMA, cache de matrizes `model_mat` no `World<128>`, semáforo SIFRPC persistente e **7 drivers IOP nativos em Rust** (`iop/rps2-*`).
* 🔊 **Áudio SPU2 & Vídeo IPU**: Sintetizador PCM zero-alloc integrado (`Synth` com `#[ps2::main(audio = true)]`), efeitos `.vag` ADPCM, streaming `.wav` via `rps2-audio.irx` e decodificação MPEG1/2 por hardware IPU (`VideoPlayer`).
* 💾 **Armazenamento, Controles & Internet Nativa (TLS 1.3)**: DualShock 2 (analógico, pressão `0..=255`, vibração e Multitap), Teclado/Mouse USB, Memory Card (`mc0:`/`mc1:` via `SaveSlot` com CRC32 e ícones 3D `.ico`), USB Mass (`mass:`), HDD (`hdd0:`/`pfs0:`), CD/DVD (`cdrom0:`), pilha TCP/IP pura em Rust (`ps2-net`), cliente **HTTPS TLS 1.3 (`ps2-tls`)** e decodificação runtime de `PNG`/`JPEG`/`BMP`/`TGA`.

---

## 🛠️ Recursos Recentes & Melhorias

* **Sintaxe Fluente & Ergonômica**: Novos builders `Entity` + `EntityExt::update`, `LightSlot`/`FogConfig`/`ShadowPlaneConfig`, `SaveSlot` com ícones 3D customizados (`icon_bytes`), `Draw::batch` (lock único), `TextStyle`/`text_styled!`, `PadHandle::nav_just_pressed` e `UiTheme`/`UiMenu::update_p0`.
* **Macro `#[ps2::main(...)]` Expandida**: Suporte a `resolution`, `depth`, `clear_color`, `audio = true`, `boot_logo` e `debug_toggle = "select"` direto no atributo de entrada.
* **Otimizações de Pipeline (60 FPS no PS2)**: Double-buffer assíncrono UCAB de GIF DMA, `ps2-vu` com COP1 hardware, streaming de áudio coalescido em 1 RPC/frame, GHASH Shoup 4-bit + Curve25519 otimizado no `ps2-tls` e RX batch zero-scratch no `rps2-smap.irx`.
* **Driver de Memory Card Robusto**: Backoff de bind compatível com `XMCSERV` (`libmc.c`), proteção contra carga duplicada de `MCMAN`/`XMCMAN`, validação de `modres` residente e atualização automática de ícones 3D `.ico`.
* **Exemplos Atualizados**: `cube-jumper` modularizado (`src/levels/`, `src/models/` com Totens de Checkpoint 3D, novas texturas `PSMT8` e ícone 3D no Memory Card) e `dino-runner` fiel ao Chrome Dino (`offline.js` com multi-hitbox, ciclo dia/noite 7 fases da Lua, som SPU2 e ícone 3D voxel do T-Rex).

---

## ✨ Sintaxe Fluente (Exemplo Rápido)

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(resolution = "640x448p", depth = 16, clear_color = 0x0A1228, debug_toggle = "select")]
fn main() {
    let cube = Entity::cube([0.0, 0.25, 0.0], 1.2)
        .tint(rgb(220, 235, 255))
        .spawn();
    let mut yaw = 0.45f32;
    let mut pitch = 0.28f32;

    while next_frame() {
        let dt = dt();
        let mv = pad(0).move_axis();
        yaw -= mv[0] * 1.4 * dt;
        pitch = (pitch - mv[1] * 1.1 * dt).clamp(-1.2, 1.2);
        cube.update(|e| {
            e.rotate(0.0, 0.7 * dt, 0.0);
        });
        set_camera_orbit([0.0, 0.0, 0.0], yaw, pitch, 5.5);

        draw_scene();
        let (_, sh) = screen_size();
        text!(
            16,
            sh.saturating_sub(24),
            CYAN,
            "{} | {:.1} FPS | RAM: {} KB | VRAM: {} KB",
            resolution_name(),
            fps(),
            free_ram_kb(),
            free_vram_kb()
        );
    }
}
```

---

## 📦 Estrutura do Workspace

* `/crates/` — 17 crates modulares em Rust:
  * `ps2` (fachada única `use ps2::prelude::*;`), `ps2-macros`, `ps2-engine`, `ps2-gs`, `ps2-vu`, `ps2-dma`, `ps2-hal`, `ps2-io`
  * `ps2-net` (TCP/IP `#![no_std]`), `ps2-tls` (RFC 8446 TLS 1.3 `#![no_std]`), `ps2-iop` & `ps2-irx` (SDK MIPS-I R3000A)
  * `ps2-formats`, `ps2-cooker`, `ps2-elf-check`, `ps2-debug-bridge`, `ps2-cli` (`rps2`)
* `/iop/` — 7 módulos IRX nativos em Rust (`rps2-core`, `rps2-dev9`, `rps2-smap`, `rps2-ata`, `rps2-usb`, `rps2-audio`, `rps2-ips`).
* `/examples/` — 13 projetos completos prontos para rodar no PS2 / PCSX2 (veja [examples/README.md](examples/README.md)).
* `/docs/` — Documentação oficial, referência completa de APIs, arquitetura e cookbook progressivo (veja [docs/README.md](docs/README.md)).
* `/toolchains/` — Target specs JSON (EE R5900 e IOP R3000A), linkscripts e IRXs compilados.

---

## 💻 Build e Execução

### 1. Instalar a CLI `rps2` e verificar ambiente
```powershell
cargo install --path crates/ps2-cli --force
rps2 doctor
```

### 2. Criar e rodar um projeto novo
```powershell
# Templates disponíveis: 3d, 2d, app
rps2 new meu-jogo -t 3d
cd meu-jogo
rps2 dev
```

### 3. Compilar e rodar os exemplos incluídos
```powershell
# Compilar e abrir direto no PCSX2
rps2 run examples/cube-jumper --release
rps2 run examples/dino-runner --release
rps2 run examples/ps2-browser --release

# Gerar ISO bootável para console real ou emulador
rps2 iso examples/cube-jumper --release
```

---

## 🧪 Testes e Verificação

Para rodar a validação completa do SDK (Clippy com `-D warnings`, todos os testes do workspace e build `--release` + validação `ps2-elf-check` dos 13 exemplos MIPS):

```powershell
rps2 verify
```

---

## 🤝 Contribuição & Changelog

- Veja [CONTRIBUTING.md](CONTRIBUTING.md) e [CONSTRAINTS.md](CONSTRAINTS.md) antes de abrir um Pull Request.
- Histórico de versões em [CHANGELOG.md](CHANGELOG.md).

## 📄 Licença

Distribuído sob licença dupla **[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)**.
Os módulos `.irx` pré-compilados em `toolchains/irx/` são redistribuídos do `ps2dev/ps2sdk` sob **AFL-2.0** (veja [toolchains/irx/README.md](toolchains/irx/README.md)).
