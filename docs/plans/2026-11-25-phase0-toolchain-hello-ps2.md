# Phase 0 Implementation Plan — Toolchain, R5900 Safety Verifier, HAL & Hello PS2

> **For agentic workers:** Follow TDD (`test-driven-development`) for every crate. Every module must stay concise (< 300–400 lines) with zero placeholders or silent error handling.

**Goal:** Deliver a working, verified Rust `#![no_std]` → PlayStation 2 EE (`.elf`) compilation pipeline running natively on Windows (`rustc +nightly` + `rust-lld`), guarded by an automated R5900 hardware errata verifier (`ps2-elf-check`), a bare-metal HAL (`ps2-hal`), shared binary contracts (`ps2-formats`), a real GS triangle demo (`hello-ps2.elf`), and the unified `ps2-cli` (`rps2`) command-line tool.

**Architecture:** Dual-mode Cargo layout where `#![no_std]` library crates (`ps2-formats`, `ps2-hal`) share pure bitfield/layout logic testable on the host while gating MIPS assembly and MMIO behind `#[cfg(target_arch = "mips")]`. The final bare-metal PS2 executable (`crates/runtime/examples/hello-ps2`) lives in an excluded package built with `rustc +nightly --target toolchains/targets/mipsel-sony-ps2-llvm.json -Zbuild-std=core,alloc`.

**Tech Stack:** Rust 1.99+ (host), Rust Nightly (`1.102.0-nightly` + `rust-src` + `llvm-tools`/`rust-lld`), MIPS R5900 (`cpu: mips2`, `+single-float,+noabicalls`, `max-atomic-width: 0`).

**Spec:** Master Plan `rustedps2_master_plan.md` (approved 2026-11-25, Approach C dual-backend progressive strategy).

## Global Constraints
- Zero monoliths: every source file stays focused and under 300–400 lines.
- Zero placeholders: no `todo!()`, `unimplemented!()`, or suppressed warnings.
- Hardware bitfields verified strictly against `ps2sdk` and `ps2tek` documentation.
- Every compiled PS2 `.elf` MUST pass `ps2-elf-check` (zero `LL`/`SC`, zero COP1 `f64`, zero MIPS32 `SPECIAL2`/`SPECIAL3` collisions with MMI, zero R5900 Short Loop Bug patterns).

## Review Focus
1. **ELF Layout Integrity:** `rust-lld` must emit ELF32 little-endian `EM_MIPS` with entry point `_start` at `0x00100000` and 16-byte aligned DMA/VU sections.
2. **R5900 Single-Float vs Double-Float:** Compiler must emit COP1 `*.s` for `f32` and software calls (never `*.d` / `ldc1` / `sdc1`) for `f64`.
3. **Short Loop Bug Detection:** `ps2-elf-check` must flag any backwards conditional branch forming a loop of ≤ 6 instructions with non-`nop` delay slot and no internal branches.
4. **GS Register & DMA/GIF Tag Packing:** Every bit shift (`XYOFFSET` `OFY << 32`, `DMAtag` `ID << 28` / `IRQ << 31`, `GIFtag` `REGS` at bits `64..127`) must be pinned by exact hex bit-pattern unit tests.
5. **Arena & Scratchpad Alignment:** All DMA-facing allocations from `ScratchpadArena`, `FrameArena`, and `LinearArena` must guarantee 16-byte alignment and fail cleanly (`None`) on exhaustion without UB.

---

### Task 1: Shared Binary Contracts (`crates/shared/ps2-formats`)
- **Files:** `Cargo.toml`, `src/lib.rs`, `src/alignment.rs`, `src/color.rs`, `src/header.rs`
- **Deliverable:** `#![no_std]` types (`Qword`, `Align16<T>`, `Rgba32`, `RpakHeader`, `Ps2MeshHeader`, `Ps2TexHeader`, `Ps2SceneHeader`) with exact layout & magic validation unit tests.

### Task 2: R5900 Static ELF Verifier (`crates/tools/ps2-elf-check`)
- **Files:** `Cargo.toml`, `src/lib.rs`, `src/elf32.rs`, `src/decoder.rs`, `src/rules.rs`, `src/main.rs`
- **Deliverable:** Zero-dependency ELF32 MIPS analyzer catching `LL`/`SC`, COP1 `f64`/`ldc1`/`sdc1`, MIPS32 `SPECIAL2`/`SPECIAL3` MMI collisions, R5900 Short Loop Bug, and invalid EE entry/load addresses.

### Task 3: Bare-Metal PS2 HAL (`crates/runtime/ps2-hal`)
- **Files:** `Cargo.toml`, `src/lib.rs`, `src/mmio.rs`, `src/syscall.rs`, `src/gs_priv.rs`, `src/gs_regs.rs`, `src/dmac.rs`, `src/gif.rs`, `src/scratchpad.rs`, `src/arena.rs`, `src/startup.rs`
- **Deliverable:** Safe register encoders, DMA Path 3 builder, 16 KB Scratchpad & deterministic Frame/Linear arenas, BIOS syscalls, and MIPS `_start` (`crt0`) with full host unit tests.

### Task 4: Native PS2 Demo Executable (`crates/runtime/examples/hello-ps2`)
- **Files:** `Cargo.toml`, `src/main.rs`
- **Deliverable:** Compiles cleanly to `hello-ps2.elf` (`0x00100000`), initializes NTSC 640×448 GS video output, animates a Gouraud-shaded RGB triangle via DMA Path 3 (`D2 -> GIF -> GS`) using `f32` hardware math, and passes `ps2-elf-check` with zero errors.

### Task 5: Unified CLI (`crates/tools/ps2-cli`)
- **Files:** `Cargo.toml`, `src/lib.rs`, `src/doctor.rs`, `src/builder.rs`, `src/runner.rs`, `src/main.rs`
- **Deliverable:** `rps2 doctor`, `rps2 build`, `rps2 check-elf`, `rps2 run` commands with unit tests and full end-to-end verification.
