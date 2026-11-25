# Phase 1 Implementation Plan — High-Performance 3D Pipeline (`ps2-dma`, `ps2-vu`, `ps2-gs`, `cube-3d`)

**Goal:** Deliver the zero-copy PlayStation 2 3D rendering foundation in `#![no_std]` Rust: EE hardware timer profiling, DMA Chain & VIFcode Path 1/2/3 builders, 16-byte aligned 3D vector/matrix/VU1 double-buffer pipeline, 4 MB GS VRAM allocator with `PSMT8` swizzling/CLUT upload and `MaterialKey` draw sorting, proved end-to-end by a real textured & lit 3D spinning cube (`cube-3d.elf`).

**Architecture:** Three focused `#![no_std]` runtime crates (`ps2-dma`, `ps2-vu`, `ps2-gs`) layered cleanly above `ps2-hal` and `ps2-formats`. All hardware bitfields, DMA chain backpatching, VIFcode encoders, VRAM block accounting, texture swizzling, and 3D math run under host `cargo test` via TDD, while MIPS hardware DMA/GS/Timer instructions compile cleanly to R5900 via `rps2 build`.

**Spec:** Master Plan `rustedps2_master_plan.md` (Phase 1).

## Review Focus
1. **GS Texture Bitfields:** `TEX0_1` (`TBW << 14`, `PSM << 20`, `TW << 26`, `TH << 30`, `TCC << 34`, `TFX << 35`, `CBP << 37`), `TRXREG` (`RRH << 32`), `ALPHA_1` (`B << 2`, `C << 4`, `D << 6`, `FIX << 32`).
2. **VIFcode Encoding:** `UNPACK` (`ADDR[0..9]`, `USN[14]`, `FLG[15]`, `NUM[16..23]`, `CMD[24..31]`), `MPG` chunking at 256-instruction limit, `DIRECT` Path 2 alignment.
3. **4 MB GS VRAM Limits:** Exact 512 pages (16,384 blocks of 256 bytes); allocator rejects overflow cleanly without wrap-around and keeps framebuffers pinned when resetting scene textures.
4. **PSMT8 -> PSMCT32 Swizzling:** Bijective mapping verified by round-trip tests across `64x64` and `128x128` textures.
5. **R5900 Hardware Safety:** `cube-3d.elf` must pass `ps2-elf-check` with zero `LL`/`SC`, zero COP1 `f64`, zero MIPS32/MMI collisions, zero Short Loop Bugs, and 100% `PT_LOAD` inside EE User RAM.

---

### Task 1: `ps2-hal` Timer 0 Profiling & Critical Sections (`DI`/`EI`)
- Create: `crates/runtime/ps2-hal/src/timer.rs`, `crates/runtime/ps2-hal/src/critical.rs`
- Test: `crates/runtime/ps2-hal/tests/timer_and_critical.rs`

### Task 2: `crates/runtime/ps2-dma` (DMA Chains + VIF1 Paths 1/2/3)
- Create: `Cargo.toml`, `src/lib.rs`, `src/vif.rs`, `src/chain.rs`, `src/sender.rs`
- Test: `crates/runtime/ps2-dma/tests/dma_vif_packets.rs`

### Task 3: `crates/runtime/ps2-vu` (16B-Aligned 3D Math, Lighting, Frustum & VU1 Double-Buffer Pipeline)
- Create: `Cargo.toml`, `src/lib.rs`, `src/math.rs`, `src/vu1.rs`
- Test: `crates/runtime/ps2-vu/tests/vu_math_and_pipeline.rs`

### Task 4: `crates/runtime/ps2-gs` (4 MB VRAM Allocator, Texture/CLUT Registers, Swizzling, Double-Buffer & Draw Sorter)
- Create: `Cargo.toml`, `src/lib.rs`, `src/vram.rs`, `src/tex_regs.rs`, `src/swizzle.rs`, `src/render.rs`
- Test: `crates/runtime/ps2-gs/tests/gs_vram_and_swizzle.rs`

### Task 5: Native PS2 3D Demo (`crates/runtime/examples/cube-3d`)
- Create: `Cargo.toml`, `build.rs`, `src/main.rs`
- Verify: `rps2 build crates/runtime/examples/cube-3d/Cargo.toml` passes `ps2-elf-check` with zero warnings/violations.
