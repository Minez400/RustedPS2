# Contrato de Qualidade — RustedPS2 (`CONSTRAINTS.md`)

Este documento fixa os padrões técnicos inegociáveis do workspace **RustedPS2**. Nenhuma alteração deve relaxar estes limites, silenciar avisos (`#[allow(...)]` sem justificativa técnica real), introduzir código incompleto (`todo!()`, `unimplemented!()`) ou pular validações.

---

## 1. Compilação, Lints e Testes

| Métrica | Padrão Obrigatório | Comando de Verificação |
|---|---|---|
| **Clippy** | **0 avisos** em todos os crates e targets | `cargo clippy --workspace --all-targets -- -D warnings` |
| **Testes de Workspace** | **100% passando** (0 testes ignorados/quebrados) | `cargo test --workspace` |
| **Build MIPS (13 exemplos)** | **100% compilando** para `mipsel-sony-ps2-llvm` | `rps2 verify` |
| **Zero `f64` no Emotion Engine** | **0 símbolos `soft-float f64`** nos ELFs MIPS | `ps2-elf-check` (executado no `rps2 build` / `rps2 verify`) |
| **Drivers IOP nativos (`iop/`)** | **100% MIPS I legal** (sem `f32`/`f64`, sem relocations inválidas) | `rps2 build-irx` + `rps2 check-irx` |
| **Dependências Runtime `#![no_std]`** | **0 crates externos** nos crates runtime (`ps2`, `ps2-hal`, `ps2-dma`, `ps2-gs`, `ps2-vu`, `ps2-io`, `ps2-engine`, `ps2-net`, `ps2-tls`, `ps2-iop`, `ps2-formats`) | Conferência em `Cargo.toml` |

---

## 2. Arquitetura Modular e Limite de Tamanho

- **Regra Zero Monolitos:** Novos arquivos Rust devem permanecer **abaixo de 350–400 linhas** e concentrar uma única responsabilidade coesa.
- **Refatoração Progressiva:** Arquivos legados acima de 400 linhas devem ser fatiados em submódulos sempre que receberem manutenção significativa (ver lista em [docs/ROADMAP_RUSTEDPS2.md](docs/ROADMAP_RUSTEDPS2.md)).
- **Separação de Camadas:**
  - `ps2-hal` / `ps2-dma` / `ps2-gs` / `ps2-vu`: acesso de hardware, registradores, DMA/GIF/VIF/VU.
  - `ps2-io` / `ps2-net` / `ps2-tls`: I/O, SIFRPC, rede TCP/IP, TLS 1.3, codecs de stream.
  - `ps2-engine`: loop de jogo, cenas, 2D/3D, física, UI, áudio, decodificação de mídia.
  - `ps2`: fachada ergonômica unificada (`use ps2::prelude::*;`).
  - `iop/*`: drivers **Thin IOP** (mínimos, zero-alloc, apenas MMIO + IRQ + ring buffer).

---

## 3. Orçamento de Hardware do PlayStation 2

| Recurso | Limite Físico | Regras do SDK |
|---|---|---|
| **EE RAM** | 32 MB (retail) | Proibido alocar buffers grandes (`> 8 KB`) na stack de `main()` ou funções recursivas; use `static` / `UnsafeCell`. |
| **Scratchpad RAM** | 16 KB (`0x7000_0000`) | Reservado para hot paths determinísticos (`ParticleEmitter`, buffers DMA curtos). |
| **GS VRAM** | 4 MB compartilhados | Preferir `depth = 16` ou texturas `PSMCT16`/`PSMT8`/`PSMT4` quando houver muitas imagens simultâneas. |
| **SPU2 RAM** | 2 MB | Efeitos `.vag` curtos na SPU2 RAM; trilhas longas sempre em streaming PCM (`AudioStream`). |
| **IOP RAM** | 2 MB | Drivers nativos `iop/*` devem ficar enxutos (tipicamente 2–12 KB cada). |
| **Alinhamento DMA** | 16 bytes (`Qword`) | Todos os buffers transferidos via DMAC/SIF/VIF/GIF devem usar `#[repr(C, align(16))]`. |

---

## 4. Documentação & Exemplos

- Toda nova API pública em `crates/ps2` deve ser documentada na página correspondente de [docs/api/README.md](docs/api/README.md).
- Todos os links relativos em `README.md`, `examples/README.md` e `docs/**/*.md` devem apontar para arquivos existentes (**0 links quebrados**).
- Nenhum arquivo temporário (`.log`, `.bak`, `.iso`, dumps de debug) deve ficar solto na raiz do repositório.
