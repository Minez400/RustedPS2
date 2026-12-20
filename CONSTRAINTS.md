# Quality Contract — RustedPS2 (`CONSTRAINTS.md`)

This document defines the non-negotiable engineering standards of the **RustedPS2** workspace. No change should weaken these limits, silence warnings (`#[allow(...)]` without technical justification), introduce incomplete stubs (`todo!()`, `unimplemented!()`), or bypass verification.

---

## 1. Compilation, Lints & Tests

| Metric | Required Standard | Verification Command |
|---|---|---|
| **Clippy** | **0 warnings** across all crates and targets | `cargo clippy --workspace --all-targets -- -D warnings` |
| **Workspace Tests** | **100% passing** (0 broken tests) | `cargo test --workspace` |
| **MIPS Build (13 examples)** | **100% compiling** for `mipsel-sony-ps2-llvm` | `rps2 verify` |
| **Zero `f64` on Emotion Engine** | **0 `soft-float f64` symbols** in MIPS ELFs | `ps2-elf-check` (run by `rps2 build` / `rps2 verify`) |
| **Native IOP Drivers (`iop/`)** | **100% legal MIPS I** (no `f32`/`f64`, no invalid relocations) | `rps2 build-irx` + `rps2 check-irx` |
| **`#![no_std]` Runtime Deps** | **0 external crates** in runtime crates (`ps2`, `ps2-hal`, `ps2-dma`, `ps2-gs`, `ps2-vu`, `ps2-io`, `ps2-engine`, `ps2-net`, `ps2-tls`, `ps2-iop`, `ps2-formats`) | Audited in `Cargo.toml` |

---

## 2. Modular Architecture & Size Limits

- **Zero Monoliths Rule:** New Rust files must stay **under 350–400 lines** with a single cohesive responsibility.
- **Progressive Refactoring:** Legacy files over 400 lines should be split into submodules whenever they undergo significant changes (see [docs/ROADMAP_RUSTEDPS2.md](docs/ROADMAP_RUSTEDPS2.md)).
- **Layer Separation:**
  - `ps2-hal` / `ps2-dma` / `ps2-gs` / `ps2-vu`: hardware access, registers, DMA/GIF/VIF/VU.
  - `ps2-io` / `ps2-net` / `ps2-tls`: I/O, SIFRPC, TCP/IP networking, TLS 1.3, stream codecs.
  - `ps2-engine`: game loop, scenes, 2D/3D, physics, UI, audio, media decoding.
  - `ps2`: unified ergonomic facade (`use ps2::prelude::*;`).
  - `iop/*`: **Thin IOP** drivers (minimal, zero-alloc, MMIO + IRQ + ring buffer only).

---

## 3. PlayStation 2 Hardware Budget

| Resource | Physical Limit | SDK Rule |
|---|---|---|
| **EE RAM** | 32 MB (retail) | Never allocate large buffers (`> 8 KB`) on `main()`'s stack or recursive functions; use `static` / `UnsafeCell`. |
| **Scratchpad RAM** | 16 KB (`0x7000_0000`) | Reserved for deterministic hot paths (`ParticleEmitter`, short DMA buffers). |
| **GS VRAM** | 4 MB shared | Prefer `depth = 16` or `PSMCT16`/`PSMT8`/`PSMT4` textures when many images are active simultaneously. |
| **SPU2 RAM** | 2 MB | Keep short `.vag` SFX in SPU2 RAM; always stream long music tracks (`AudioStream` / `Music`). |
| **IOP RAM** | 2 MB | Native `iop/*` drivers must remain tiny (typically 2–12 KB each). |
| **DMA Alignment** | 16 bytes (`Qword`) | All DMAC/SIF/VIF/GIF buffers must use `#[repr(C, align(16))]`. |

---

## 4. Documentation & Examples

- Every new public API in `crates/ps2` must be documented in the matching page under [docs/api/README.md](docs/api/README.md).
- Every relative link in `README.md`, `examples/README.md`, and `docs/**/*.md` must resolve to an existing file (**0 broken links**).
- No temporary files (`.log`, `.bak`, `.iso`, debug dumps) may remain at the repository root.
