# RustedPS2

Ecossistema modular em **Rust** para criar jogos 3D/2D e programas homebrew altamente otimizados para **PlayStation 2 (MIPS R5900 / Emotion Engine / VU0 / VU1 / Graphics Synthesizer)**, com roadmap para asset cooker offline e editor visual desktop inspirado na **Pyrite64**.

## Fase 0 Concluída (Toolchain Nativo + HAL + Verificador R5900 + Hello PS2)

| Componente | Caminho | Responsabilidade |
| :--- | :--- | :--- |
| Target R5900 LLVM | `toolchains/targets/mipsel-sony-ps2-llvm.json` | Target bare-metal `mips2`, `+single-float`, `max-atomic-width = 0`, `-disable-mips-delay-filler`, `rust-lld` |
| Linker Script EE | `toolchains/linkscripts/ps2_ee.ld` | Mapa EE RAM (`0x00100000`), alinhamento 16B para DMA/VU, Scratchpad `0x70000000 (NOLOAD)` |
| `ps2-formats` | `crates/shared/ps2-formats` | Contratos `#![no_std]` alinhados em 16B compartilhados entre PC e PS2 (`Qword`, `Rgba32`, `.rpak`, `.ps2mesh`, `.ps2tex`) |
| `ps2-elf-check` | `crates/tools/ps2-elf-check` | Verificador estático de ELF R5900 (detecta `LL`/`SC`, COP1 `f64`, colisões MIPS32/MMI, Short Loop Bug e segmentos fora da EE RAM) |
| `ps2-hal` | `crates/runtime/ps2-hal` | Bare-metal HAL `#![no_std]`: `crt0` (`_start`), syscalls BIOS, MMIO `sd`/`ld` 64-bit, GS, DMAC, GIF `A+D`, `BumpArena` / Scratchpad |
| `hello-ps2` | `crates/runtime/examples/hello-ps2` | Demo nativo PS2 (triângulo RGB Gouraud girando via DMA Path 3 → GIF → GS com FPU `f32` em hardware) |
| `rps2` (`ps2-cli`) | `crates/tools/ps2-cli` | CLI unificada (`doctor`, `build`, `check-elf`, `run`) |

## Comandos Rápidos

```powershell
# 1. Diagnosticar ambiente Rust / Nightly / PCSX2
cargo run -p ps2-cli --bin rps2 -- doctor

# 2. Rodar toda a suíte de testes e Clippy no host
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# 3. Compilar e validar o executável nativo de PS2 (gera hello-ps2.elf)
cargo run -p ps2-cli --bin rps2 -- build crates/runtime/examples/hello-ps2/Cargo.toml

# 4. Compilar, validar e abrir no PCSX2
cargo run -p ps2-cli --bin rps2 -- run crates/runtime/examples/hello-ps2/Cargo.toml --pcsx2 "C:\caminho\para\pcsx2-qt.exe"
```
