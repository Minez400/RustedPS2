# Phase 3 Implementation Plan — `ps2-io`, `ps2-engine`, Templates & 3D+HUD Demo

**Goal:** Build the `#![no_std]` PlayStation 2 I/O layer (`ps2-io`), data-oriented 3D/2D game & homebrew engine (`ps2-engine`), shared binary `.ps2scene` format (`ps2-formats`), `rps2 new` project templates (`game-3d`, `game-2d`, `homebrew-app`), and a verified 60 FPS PS2 demo (`engine-demo.elf` / `engine-demo.iso`) combining 3D SoA scene rendering with a crisp 2D GS HUD.

**Architecture & Contracts (Verified against `ps2sdk` & `ps2tek`):**
- `crates/shared/ps2-formats/src/scene.rs`: `#![no_std]` binary `.ps2scene` (`PS2S` v1) shared between PS2 runtime and upcoming Phase 4 RustedPS2 Studio.
- `crates/runtime/ps2-io`:
  - `sif.rs`: SBUS (`0x1000_F200..F240`), SIF0/SIF1 DMA bases, `SifRpcHeader`, verified server IDs (`0x8000_0001` FILEIO, `0x8000_0006` LOADFILE, `0x8000_0100`/`0x8000_010F` PADMAN).
  - `pad.rs`: Exact `libpad.h` 16-bit active-low button masks (`PAD_SELECT=0x0001..PAD_SQUARE=0x8000`), edge transitions (`just_pressed`/`just_released`), radial deadzone analog sticks.
  - `spu2.rs`: 48-voice dual-core allocator, 2 MB SPU2 RAM allocator (16B aligned above `0x5010`), `.vag` parser, exact pitch (`hz * 4096 / 48000`), ADSR encoder.
  - `vfs.rs`: PS2 mount-point path normalizer (`host:`, `cdrom0:` ISO9660 `;1`, `mass:`, `mc0:`) + zero-copy `#![no_std]` `RpakSliceReader`.
- `crates/runtime/ps2-engine`:
  - `ecs.rs`: Fixed-capacity SoA `World<MAX>` with generational `EntityId`, 16B-aligned `Vec4` arrays, `.ps2scene` binary loader, instant `clear()`.
  - `camera.rs`: Right-handed `look_at`, `perspective`, `view_projection`, `Frustum`.
  - `collision.rs`: `Aabb`, `BoundingSphere`, `Ray`, flat zero-alloc `BvhTree<MAX_NODES>`.
  - `font.rs`: Embedded 8x8 ASCII bitmap font (`0x20..=0x7E`) + `PSMT8` texture/CLUT generator and GS Sprite fallback renderer.
  - `ui.rs`: `UiBatch` (panels, borders, progress bars, bitmap text) + `MenuState` D-Pad navigation for games and homebrew apps.
  - `light.rs`: `LightRig` (ambient + up to 3 directional lights, Gouraud evaluator).
- `crates/tools/ps2-cli/src/scaffold.rs`: `rps2 new <dir> [--template game-3d|game-2d|homebrew-app]`.
- `crates/runtime/examples/engine-demo`: Native PS2 ELF + bootable ISO demonstrating `World`, `Camera`, `LightRig`, `BvhTree`, and 2D GS HUD at 60 FPS.

**Verification Gate:**
- TDD tests for every crate (`cargo test --workspace`)
- Zero clippy warnings (`cargo clippy --workspace --all-targets -- -D warnings`)
- Native MIPS build + `ps2-elf-check` PASS + bootable ISO for `hello-ps2`, `cube-3d`, and `engine-demo`.
