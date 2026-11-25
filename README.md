# RustedPS2

Ecossistema modular em **Rust** para criar jogos 3D/2D e programas homebrew altamente otimizados para **PlayStation 2 (MIPS R5900 / Emotion Engine / VU0 / VU1 / Graphics Synthesizer)**, com asset cooker offline 100% Pure Rust e editor visual desktop inspirado na **Pyrite64**.

## Fases Concluídas (Fase 0 + Fase 1 + Fase 2)

| Componente | Caminho | Responsabilidade |
| :--- | :--- | :--- |
| Target R5900 LLVM | `toolchains/targets/mipsel-sony-ps2-llvm.json` | Target bare-metal `mips2`, `+single-float`, `max-atomic-width = 0`, `-disable-mips-delay-filler`, `rust-lld` |
| Linker Script EE | `toolchains/linkscripts/ps2_ee.ld` | Mapa EE RAM (`0x00100000`), alinhamento 16B para DMA/VU, Scratchpad `0x70000000 (NOLOAD)` |
| `ps2-formats` | `crates/shared/ps2-formats` | Contratos `#![no_std]` alinhados em 16B compartilhados PC ↔ PS2 (`Qword`, `Rgba32`, `Ps2VertexPacked`, `Ps2VuChunkDesc`, `RpakEntry`, `fnv1a_64`) |
| `ps2-elf-check` | `crates/tools/ps2-elf-check` | Verificador estático de ELF R5900 (`LL`/`SC`, COP1 `f64`, colisões MIPS32/MMI, Short Loop Bug e limites `PT_LOAD`) |
| `ps2-hal` | `crates/runtime/ps2-hal` | Bare-metal HAL `#![no_std]`: `crt0`, syscalls BIOS, MMIO `sd`/`ld` 64-bit, GS, DMAC, GIF `A+D`, Timer 0 (`BUSCLK`), `DI`/`EI` e `BumpArena` |
| `ps2-dma` | `crates/runtime/ps2-dma` | Builder *zero-copy* de DMA Chains (`CNT`/`REF`/`END`) e encoders `VIF1` (Paths 1, 2 e 3) |
| `ps2-vu` | `crates/runtime/ps2-vu` | Matemática 3D alinhada a 16B (`Vec4`/`Mat4`/`Frustum`/Gouraud em `f32` puro) e gerenciador de double-buffer + `MPG` da VU1 |
| `ps2-gs` | `crates/runtime/ps2-gs` | Alocador exato dos **4 MB de VRAM**, encoders `TEX0`/`BITBLTBUF`/`ALPHA`, swizzling `PSMT8→PSMCT32`, double-buffering e `DrawQueue` por `MaterialKey` |
| `ps2-cooker` | `crates/tools/ps2-cooker` | Pipeline offline 100% Pure Rust: `glTF→.ps2mesh` (GS-ADC tri-strips + VU1 chunks), `PNG→.ps2tex` (CLUT Median-Cut + swizzle), `WAV→.vag` (SPU2 4-bit ADPCM), `.rpak` (2048B) e `.iso` ISO9660 + `SYSTEM.CNF` |
| `hello-ps2` & `cube-3d` | `crates/runtime/examples/` | Demos nativos PS2 (`.elf` + `.iso` bootável) verificados pelo `ps2-elf-check` |
| `rps2` (`ps2-cli`) | `crates/tools/ps2-cli` | CLI unificada (`doctor`, `build`, `check-elf`, `run`, `cook-tex`, `cook-mesh`, `cook-audio`, `pack`, `iso`) |

## Comandos Rápidos

```powershell
# 1. Diagnosticar ambiente Rust / Nightly / PCSX2
cargo run -p ps2-cli --bin rps2 -- doctor

# 2. Rodar toda a suíte de testes e Clippy no host
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# 3. Compilar e validar executáveis nativos de PS2 (.elf)
cargo run -p ps2-cli --bin rps2 -- build crates/runtime/examples/cube-3d/Cargo.toml

# 4. Cozinhar assets (Blender glTF, PNG, WAV) e gerar ISO bootável de PS2
cargo run -p ps2-cli --bin rps2 -- cook-tex sprite.png sprite.ps2tex --psm psmt8
cargo run -p ps2-cli --bin rps2 -- cook-mesh model.glb model.ps2mesh
cargo run -p ps2-cli --bin rps2 -- cook-audio sfx.wav sfx.vag
cargo run -p ps2-cli --bin rps2 -- pack assets.rpak model.ps2mesh sprite.ps2tex sfx.vag
cargo run -p ps2-cli --bin rps2 -- iso crates/runtime/examples/cube-3d/target/mipsel-sony-ps2-llvm/release/cube-3d.elf cube-3d.iso --vmode ntsc
```
