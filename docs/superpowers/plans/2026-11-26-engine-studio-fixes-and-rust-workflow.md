# RustedPS2 Stability, PS2 Hardware I/O, 128 MB RAM & Real Rust Project Workflow Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix all reported runtime and Studio bugs—broken 3-cube depth/face rendering, non-functioning PS2 controller buttons, 128 MB EE RAM reporting as 32 MB, and Studio failing to open/save real Rust projects—while turning RustedPS2 Studio into a genuine Rust-first PS2 project environment.

**Architecture:** Fix root causes cleanly in `#![no_std]` runtime crates first (`ps2-hal`, `ps2-io`, `ps2-engine`, `ps2`), then build bidirectional project/scene I/O in `studio-core` and a Rust code editor + detached runner + fixed UI controls in `studio-app` and `ps2-cli`. Keep every module single-purpose and under ~300–400 lines, reusing existing encoders (`ps2_formats`, `ps2_hal`, `ps2_gs`, `ps2_vu`) rather than duplicating math or wire packets.

**Tech Stack:** Rust `#![no_std]` (`mipsel-sony-ps2-llvm` via `+nightly -Z build-std=core`), EE BIOS syscalls (`0x12`, `0x16`, `0x40..0x44`, `0x76..0x7A`, `0x7F`), PS2 GS (`ZBUF`/`TEST`/`TEX1`/`DTHE`/`XYZ2`), SIFRPC + `LOADFILE` (`0x80000006`) + `PADMAN` (`rom0:XSIO2MAN`/`rom0:XPADMAN` & `SIO2MAN`/`PADMAN`), `egui` / `egui_dock 0.17` (`studio-app`).

**Spec / Source Grounding:**
- EE Syscalls & SIFRPC/PADMAN: `ps2dev/ps2sdk` (`ee/kernel/include/syscallnr.h`, `common/include/sifcmd-common.h`, `ee/kernel/include/sifrpc.h`, `ee/kernel/src/loadfile.c`, `ee/rpc/pad/src/libpad.c`).
- GS Depth & Texture Filtering: `ps2tek` GS `ZBUF` (`PSMZ16S` max `0xFFFF` vs `PSMZ24` max `0xFFFFFF`), `TEX1`, `DTHE`.
- Pyrite64 UI & Project Architecture Reference (`HailToDodongo/pyrite64`):
  - `src/editor/pages/launcher.cpp` (Welcome Launcher Screen with iconic `Create Project` / `Open Project` / `Toolchain` cards + recent projects instead of booting into fake hardcoded cubes)
  - `src/editor/imgui/theme.cpp` (Matte neutral charcoal-slate dark palette, crisp 1px dividers, compact property rows)
  - `src/editor/pages/editorScene.cpp` (`Graph | Scene | Layers` left dock, `3D-Viewport | Node Graph | Code` center tabs, `Object | Asset` right inspector with `+ Add Component`, `Files | Log` bottom dock)
  - `src/editor/pages/parts/assetsBrowser.cpp` (left category rail `Scenes | Assets | Scripts | Cooked` + right visual thumbnail card grid)

## Global Constraints

- Pure `#![no_std]` and zero runtime heap allocation in frame loops across all crates under `crates/runtime/`.
- No `TODO`, `unimplemented!()`, `todo!()`, dummy stubs, or silenced compiler/clippy warnings anywhere.
- Keep every source file cohesive and under 300–400 lines (split helpers into dedicated submodules).
- Every PS2 hardware constant, syscall ID, or SIFRPC packet struct must be verified verbatim against `ps2dev/ps2sdk` upstream headers before editing MIPS assembly/FFI code (`source-driven-development`).
- Every task ends with `cargo test`, `cargo clippy --workspace --all-targets -- -D warnings`, MIPS ELF build verification (`rps2 build`), and a focused git commit.

## Review Focus

- **PSMZ16S vs PSMZ24 depth saturation:** Vertices emitted in 16-bit depth mode must scale Z into `0..=65_535` (not `8_388_607`), otherwise back/overlapping cube faces saturate to `0xFFFF` and fail `GEQUAL`.
- **DualShock 2 BIOS variation (SCPH-10000 vs SCPH-30000+ / PCSX2):** Trying `rom0:XSIO2MAN`/`rom0:XPADMAN` must gracefully fall back to `rom0:SIO2MAN`/`rom0:PADMAN` and support both NEW (`0x80000100`) and OLD (`0x8000010F`) RPC IDs without hanging at boot if a controller is unplugged.
- **DMA cache coherency on EE:** Reading IOP-written `pad_data` through cached KUSEG returns stale zeros on real PS2 / strict PCSX2 cache emulation; all DMA receive/status buffers must be 64-byte aligned and read through uncached KSEG1 (`addr | 0x2000_0000`).
- **128 MB RAM backwards compatibility on 32 MB PS2s:** Linker base remains within `0x0010_0000..0x0200_0000` (32 MB compatible), while runtime `GetMemorySize()` (`0x7F`) dynamically unlocks stack + heap bounds up to 128 MB (`0x0800_0000`) when available.
- **Lossless real project open/save without destroying user Rust code:** `StudioProject::open_from_dir` and `save_to_disk` must preserve user `src/main.rs` untouched, never inject demo cubes into pure-Rust or newly created crates, and gracefully handle corrupt/missing `.ps2scene` or `rps2.toml` files.

---

## File Structure Overview

- **Modify:** `crates/runtime/ps2-engine/src/world_renderer.rs` — depth-aware Z scale, exact view-space perspective backface culling, explicit GS `TEX1`/`DTHE`/`ALPHA` state per 3D pass.
- **Modify:** `crates/runtime/ps2-engine/src/mesh_loader.rs` — depth-aware Z scale matching `zb_psm` and strip restart guard on clipped vertices.
- **Create:** `crates/runtime/ps2-engine/src/clipper.rs` — `#![no_std]` zero-alloc clip-space Sutherland-Hodgman clipper (near plane + GS 12.4 guard band).
- **Modify:** `crates/runtime/ps2-engine/src/app.rs` & `app_media.rs` — pass `zb_psm` into 3D passes, poll hardware `PadManDriver` in `begin_frame()`, flush rumble, allow scene entity lookup.
- **Modify:** `crates/runtime/examples/cube-3d/src/main.rs` — fix world-space vs view-space backface cull and clean UV orientation.
- **Modify:** `crates/runtime/ps2-hal/src/syscall.rs`, `startup.rs`, `mem.rs` — add `GetMemorySize` (`0x7F`), DMAC/SIF/Sema syscalls, dynamic `SetupHeap`, runtime `EeMemoryLayout` RAM sizing.
- **Modify:** `crates/runtime/ps2-engine/src/telemetry.rs`, `overlay.rs`, `crates/runtime/ps2/src/api.rs`, `prelude.rs` — expose `total_ram_kb()`/`total_ram_mb()`, dynamic `ee_total_bytes`.
- **Create:** `crates/runtime/ps2-io/src/sif_rpc.rs` & `crates/runtime/ps2-io/src/pad_driver.rs` — pure-Rust SIFCMD/SIFRPC + `LoadFile` + `PADMAN` DualShock 2 driver.
- **Modify:** `crates/runtime/ps2-io/src/lib.rs`, `crates/runtime/ps2-engine/Cargo.toml` — export and wire `pad_driver`.
- **Modify:** `crates/studio/studio-core/src/settings.rs`, `project.rs`, `memory_budget.rs` — `EeRamProfile` (`32`/`64`/`128` MB), `SceneSnapshot::from_ps2scene_bytes`, real project open/save.
- **Create:** `crates/studio/studio-core/src/project_io.rs` — `rps2.toml` parser/writer + `scenes/*.ps2scene` + `scenes/*.meta.toml` disk persistence & `StudioProject::open_from_dir`.
- **Create:** `crates/studio/studio-app/src/panels/code_editor.rs` — built-in Rust source explorer & editor (`src/*.rs`, `Cargo.toml`, `rps2.toml`, `+ New Script`, Open in VS Code).
- **Create:** `crates/studio/studio-app/src/panels/launcher.rs` — Pyrite64-inspired Welcome Launcher Screen (`Create Project`, `Open Project`, `Toolchain` cards + Recent Projects & Examples).
- **Create:** `crates/studio/studio-app/src/panels/layers_panel.rs` — Pyrite64-style `Layers` inspector (`L0..L7` visibility, depth & blend settings).
- **Create:** `crates/studio/studio-app/src/theme.rs` — Pyrite64 matte dark charcoal-slate theme (`window_fill`, `panel_fill`, collapsible component card styling).
- **Modify:** `crates/tools/ps2-cli/src/scaffold.rs` & `runner.rs` — full `rps2.toml`, `.vscode/settings.json`, scene-aware `build.rs`, detached `spawn_in_emulator()`.
- **Modify:** `crates/studio/studio-app/src/main.rs`, `app.rs`, `commands.rs`, `menu_toolbar.rs`, `panels/*`, `viewport/*` — real project open/startup, `Files` thumbnail grid (`Scenes | Assets | Scripts | Cooked`), Pyrite64 `Object | Asset` accordion inspector with `+ Add Component` & 8x2 collision matrix, top-right XYZ orientation gizmo, and UI bug fixes.

---

### Task 1: Fix 3-Cube 3D Rendering Artifacts, Depth Precision & Clipping

**Files:**
- Create: `crates/runtime/ps2-engine/src/clipper.rs`
- Modify: `crates/runtime/ps2-engine/src/lib.rs`
- Modify: `crates/runtime/ps2-engine/src/world_renderer.rs`
- Modify: `crates/runtime/ps2-engine/src/mesh_loader.rs`
- Modify: `crates/runtime/ps2-engine/src/app.rs:343-357`
- Modify: `crates/runtime/ps2-engine/src/app_media.rs:115-129`
- Modify: `crates/runtime/ps2-engine/src/layers_app.rs:154-167`
- Modify: `crates/runtime/examples/cube-3d/src/main.rs:150-169`
- Test: `crates/runtime/ps2-engine/tests/renderer_3d_tests.rs`

**Interfaces:**
- Produces in `clipper.rs`:
  - `pub struct ClipVert { pub clip: Vec4, pub uv: [f32; 2] }`
  - `pub fn clip_triangle_near_and_guard(tri: [ClipVert; 3], out: &mut [ClipVert; 9]) -> usize`
- Produces in `world_renderer.rs`:
  - `pub fn max_z_for_psm(zb_psm: PixelStorageMode) -> f32`
  - `pub fn is_face_front_facing(mv: &Mat4, face: &CubeFace) -> bool`
  - `WorldPassDesc` gains `pub zb_psm: PixelStorageMode` and `pub bilinear: bool`.
- Produces in `mesh_loader.rs`:
  - `MeshRenderTarget` gains `pub zb_psm: PixelStorageMode`.

- [ ] **Step 1: Write failing tests for Z-scale per depth mode, perspective culling, and clip-space near clipping**

Create `crates/runtime/ps2-engine/tests/renderer_3d_tests.rs`:
```rust
use ps2_engine::camera::Camera;
use ps2_engine::clipper::{clip_triangle_near_and_guard, ClipVert};
use ps2_engine::world_renderer::{is_face_front_facing, max_z_for_psm, CUBE_FACES};
use ps2_formats::PixelStorageMode;
use ps2_vu::math::{Mat4, Vec4};

#[test]
fn depth_z_scale_matches_16bit_and_24bit_zbuffer_limits() {
    assert_eq!(max_z_for_psm(PixelStorageMode::Psmz16s), 65_535.0);
    assert_eq!(max_z_for_psm(PixelStorageMode::Psmz24), 16_777_215.0);
}

#[test]
fn perspective_culling_accepts_front_faces_and_rejects_back_faces_off_axis() {
    let cam = Camera::new(Vec4::point(0.0, 0.85, 6.2), Vec4::point(0.0, -0.1, 0.0), 640.0 / 448.0);
    let view = cam.view_matrix();
    let mv_center = view;
    assert!(is_face_front_facing(&mv_center, &CUBE_FACES[0])); // +Z faces camera
    assert!(!is_face_front_facing(&mv_center, &CUBE_FACES[1])); // -Z away
    assert!(!is_face_front_facing(&mv_center, &CUBE_FACES[5])); // -Y bottom faces away

    // Rotated cube where view_n.z is barely negative (< 0) OR slightly positive:
    // off-axis left cube (-3.0 in X) with +X face pointing toward camera must stay visible.
    let mv_left = view.mul_mat4(&Mat4::translation(-3.0, 0.0, 0.0));
    assert!(is_face_front_facing(&mv_left, &CUBE_FACES[2])); // +X inner side visible from X=0 camera!
}

#[test]
fn clipper_slices_triangle_crossing_near_plane_without_nan_or_overflow() {
    let tri = [
        ClipVert { clip: Vec4::new(-1.0, -1.0, 0.5, 0.5), uv: [0.0, 0.0] },
        ClipVert { clip: Vec4::new(1.0, -1.0, 0.5, 0.5), uv: [1.0, 0.0] },
        ClipVert { clip: Vec4::new(0.0, 1.0, -2.0, -0.5), uv: [0.5, 1.0] }, // behind camera!
    ];
    let mut out = [ClipVert::ZERO; 9];
    let count = clip_triangle_near_and_guard(tri, &mut out);
    assert!(count >= 4 && count <= 9);
    for v in &out[..count] {
        assert!(v.clip.w >= 0.05);
    }
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p ps2-engine --test renderer_3d_tests`
Expected: FAIL because `clipper`, `max_z_for_psm`, and `is_face_front_facing` do not exist yet.

- [ ] **Step 3: Implement `crates/runtime/ps2-engine/src/clipper.rs`**

Write a zero-alloc Sutherland-Hodgman polygon clipper on fixed stack buffers `[ClipVert; 9]`:
- Near plane: `clip.z + clip.w >= 0.0` AND `clip.w >= 0.05` (prevents `1.0 / clip.w` blowup).
- Guard-band X/Y planes: `clip.x <= 2.5 * clip.w`, `clip.x >= -2.5 * clip.w`, `clip.y <= 2.5 * clip.w`, `clip.y >= -2.5 * clip.w` (ensures projected screen coordinates never hit the `coord_to_gs_fixed4` `[0..4095.9]` clamp distortion).
- Linearly interpolates `clip: Vec4` and `uv: [f32; 2]` across clipped edges cleanly (`#![no_std]` pure math).

- [ ] **Step 4: Fix `world_renderer.rs`, `mesh_loader.rs`, `app.rs`, `app_media.rs`, `layers_app.rs`, and `cube-3d/src/main.rs`**

1. Export `pub mod clipper;` in `crates/runtime/ps2-engine/src/lib.rs`.
2. In `world_renderer.rs`:
   - Add `pub fn max_z_for_psm(zb_psm: PixelStorageMode) -> f32` returning `65_535.0` for `Psmz16s` and `16_777_215.0` (or `8_388_607.0` — wait: test PCSX2 24-bit `PSMZ24` exact max `16_777_215.0` vs `8_388_607.0`; `16_777_215.0` (`0xFF_FFFF`) uses full 24 bits safely within `u32`).
   - Add `pub fn is_face_front_facing(mv: &Mat4, face: &CubeFace) -> bool`: transform `local_n` into `view_n` and `face.verts[0]` into `view_p`, return `view_p.dot3(view_n) < 0.0`.
   - Fix `QUAD_UVS` orientation (`[[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]` matching `cube-3d/src/mesh.rs`).
   - Set GS state explicitly at start of `render_world_3d_layer`:
     - `Tex1_1`: `1 | ((bilinear as u64) << 5) | ((bilinear as u64) << 6)` (`LCM=1, MMAG/MMIN`).
     - `Alpha1`: `AlphaConfig::STANDARD_BLEND`.
     - `Dthe`: `u64::from(matches!(pass.zb_psm, PixelStorageMode::Psmz16s))` (smooth hardware dithering in 16-bit FB!).
   - Run triangles through `clip_triangle_near_and_guard` and fan-emit clipped vertices using `z_max = max_z_for_psm(pass.zb_psm)`.
3. In `mesh_loader.rs`: add `pub zb_psm: PixelStorageMode` to `MeshRenderTarget`, use `max_z_for_psm(target.zb_psm)` instead of hardcoded `8_388_607.0`, and set `Tex1_1` explicitly.
4. Thread `zb_psm: self.depth.zb_psm()` and `bilinear: true` into `app.rs`, `app_media.rs`, and `layers_app.rs`.
5. In `examples/cube-3d/src/main.rs`: compute `view_n` and `view_p = (view * model).mul_vec4(Vec4::point(face.verts[0]...))` instead of `world_normal.z > -0.15`.

- [ ] **Step 5: Run tests + clippy + verify all 6 MIPS ELFs**

Run: `cargo test -p ps2-engine --test renderer_3d_tests`
Run: `cargo test --workspace`
Run: `cargo run -p ps2-cli -- build crates/runtime/examples/engine-demo/Cargo.toml`
Expected: PASS on all host tests, zero clippy warnings, clean ELF verification.

- [ ] **Step 6: Commit Task 1**

```bash
git add -A
git commit -m "fix(render): match Z scale to 16/24-bit Z-buffer, use perspective cull and clip-space clipper"
```

---

### Task 2: Enable Dynamic 32 MB / 128 MB EE RAM Detection & Syscall Support

**Files:**
- Modify: `crates/runtime/ps2-hal/src/syscall.rs`
- Modify: `crates/runtime/ps2-hal/src/startup.rs`
- Modify: `crates/runtime/ps2-hal/src/mem.rs`
- Modify: `crates/runtime/ps2-hal/tests/hal_encoding.rs`
- Modify: `crates/runtime/ps2-engine/src/telemetry.rs`
- Modify: `crates/runtime/ps2/src/api.rs`
- Modify: `crates/runtime/ps2/src/prelude.rs`
- Modify: `crates/runtime/examples/engine-demo/src/main.rs` (show total & free RAM)
- Test: `crates/runtime/ps2-hal/tests/mem_128mb_tests.rs`

**Interfaces:**
- Produces in `ps2-hal/src/syscall.rs`:
  - `pub const SYS_GET_MEMORY_SIZE: u32 = 0x7F;` (`__NR_GetMemorySize` verified in `ps2sdk/ee/kernel/include/syscallnr.h`)
  - `pub fn get_memory_size() -> usize`
- Produces in `ps2-hal/src/mem.rs`:
  - `pub const EE_RETAIL_RAM_BYTES: usize = 32 * 1024 * 1024;`
  - `pub const EE_DEVKIT_RAM_BYTES: usize = 128 * 1024 * 1024;`
  - `EeMemoryLayout` gains `pub total_ram_bytes: usize` and `EeMemoryLayout::from_bounds_and_total(...)`.
  - `pub fn detected_ee_ram_bytes() -> usize`
- Produces in `ps2/src/api.rs` & `prelude.rs`:
  - `pub fn total_ram_bytes() -> usize`, `pub fn total_ram_kb() -> usize`, `pub fn total_ram_mb() -> f32`

- [ ] **Step 1: Verify `syscallnr.h` & `ps2sdk` `crt0` / `SetupHeap` upstream docs before editing**

Verify verbatim from `https://github.com/ps2dev/ps2sdk/blob/master/ee/kernel/include/syscallnr.h` and `ee/startup/src/crt0.S` how `GetMemorySize` (`0x7F`), `SetupThread` (`0x3C`, returning SP in `$v0`), and `SetupHeap` (`0x3D`, `-1` or explicit size) behave on 32 MB and 128 MB EE configurations.

- [ ] **Step 2: Write failing tests for 32 MB and 128 MB EE RAM telemetry**

Create `crates/runtime/ps2-hal/tests/mem_128mb_tests.rs`:
```rust
use ps2_hal::mem::{EeMemoryLayout, EE_DEVKIT_RAM_BYTES, EE_MAIN_RAM_BYTES};

#[test]
fn ee_memory_layout_scales_dynamically_for_128mb_pcsx2_devkit_mode() {
    let bss_end = 0x0018_0000;
    let stack_size = 0x0004_0000;
    let total_128 = EE_DEVKIT_RAM_BYTES; // 128 MB = 0x0800_0000
    let layout = EeMemoryLayout::from_detected_ram(bss_end, bss_end, stack_size, total_128, total_128 - 4096);

    assert_eq!(layout.total_ram_bytes, 128 * 1024 * 1024);
    // ~126.5 MB free instead of being capped at 31 MB!
    assert!(layout.ee_free_kb(0) > 128_000);
    assert_eq!(EE_MAIN_RAM_BYTES, 32 * 1024 * 1024);
}
```

- [ ] **Step 3: Run test to verify it fails**

Run: `cargo test -p ps2-hal --test mem_128mb_tests`
Expected: FAIL (`from_detected_ram` and `EE_DEVKIT_RAM_BYTES` undefined).

- [ ] **Step 4: Implement `get_memory_size()`, dynamic `_start` heap setup, and `EeMemoryLayout`**

1. In `ps2-hal/src/syscall.rs`: add `_ps2_sys_get_memory_size` (`addiu $3, $0, 0x7F; syscall 0`) returning `i32` -> `usize`.
2. In `ps2-hal/src/startup.rs`: keep `SetupThread` with `stack = -1`, then call `GetMemorySize` (`0x7F`) in `_start`, compute `heap_size = total_ram - __stack_size - __heap_start`, and pass that dynamic `heap_size` to `SetupHeap` (`0x3D`) so 128 MB mode gives full heap range while ELFs still link under 32 MB `MEMORY` bounds cleanly!
3. In `ps2-hal/src/mem.rs`:
   - Keep `EE_MAIN_RAM_BYTES` (`32 MB`) for backwards compat, add `EE_DEVKIT_RAM_BYTES` (`128 MB`).
   - Implement `detected_ee_ram_bytes()` (calls `syscall::get_memory_size()` on `mips`, falls back cleanly to `EE_MAIN_RAM_BYTES` if kernel returns `<= 0`).
   - Implement `EeMemoryLayout::from_detected_ram(...)` computing `stack_top = total_ram_bytes - 0x100`, `stack_base = stack_top - stack_size`, `heap_total = stack_base - heap_start`.
   - In `EeMemoryLayout::current()` on `mips`: read `__stack_size` (`stack_top - stack_base` linker constant `0x40000`) and query `detected_ee_ram_bytes()`, rather than static 32 MB `__stack_top` (`0x01FFFF00`)!
4. Update `ps2-engine/src/telemetry.rs` (`ee_total_bytes: ee.total_ram_bytes`) and expose `total_ram_bytes()`, `total_ram_kb()`, `total_ram_mb()` in `ps2::api` + `prelude`.

- [ ] **Step 5: Run tests, clippy, and verify `engine-demo` ELF**

Run: `cargo test -p ps2-hal -p ps2-engine -p ps2`
Run: `cargo run -p ps2-cli -- build crates/runtime/examples/engine-demo/Cargo.toml`
Expected: PASS, 0 warnings, clean ELF.

- [ ] **Step 6: Commit Task 2**

```bash
git add -A
git commit -m "feat(hal,telemetry): dynamically detect 32/128MB EE RAM via GetMemorySize syscall 0x7F"
```

---

### Task 3: Pure-Rust DualShock 2 Controller Driver (`SIFCMD`, `SIFRPC`, `LoadFile`, `PADMAN`)

**Files:**
- Modify: `crates/runtime/ps2-hal/src/syscall.rs` (DMAC/SIF/Sema syscalls + `uncached_ptr`)
- Modify: `crates/runtime/ps2-io/src/sif.rs`
- Create: `crates/runtime/ps2-io/src/sif_rpc.rs`
- Create: `crates/runtime/ps2-io/src/pad_driver.rs`
- Modify: `crates/runtime/ps2-io/src/lib.rs`
- Modify: `crates/runtime/ps2-engine/src/app.rs` (`Ps2App::init` + `begin_frame`)
- Test: `crates/runtime/ps2-io/tests/pad_sif_packets.rs`

**Interfaces:**
- Produces in `ps2-io/src/sif_rpc.rs`:
  - `pub struct SifRpcClientData` (`#[repr(C, align(64))]`)
  - `pub fn sif_init_rpc() -> bool`
  - `pub fn sif_bind_rpc(client: &mut SifRpcClientData, server_id: u32, mode: u32) -> i32`
  - `pub fn sif_call_rpc(client: &mut SifRpcClientData, fno: u32, send: &[u8], recv: &mut [u8]) -> i32`
  - `pub fn sif_load_module(path: &str) -> Result<i32, i32>`
- Produces in `ps2-io/src/pad_driver.rs`:
  - `pub struct PadManDriver`
  - `impl PadManDriver { pub fn init_hardware(&mut self) -> bool; pub fn poll(&mut self, port0: &mut PadState, port1: &mut PadState); }`

- [ ] **Step 1: Verify exact `ps2sdk` wire layouts (`sifcmd.c`, `sifrpc.c`, `loadfile.c`, `libpad.c`)**

Fetch raw upstream `ps2sdk` files (`ee/kernel/include/sifrpc.h`, `common/include/sifrpc-common.h`, `ee/kernel/src/sifcmd.c`, `ee/kernel/src/sifrpc.c`, `common/include/loadfile-common.h`, `ee/rpc/pad/src/libpad.c`) so every field offset, byte count, `SIF_RPC_M_WAIT`, `PAD_RPCCMD_*`, and `pad_data` offset matches Sony IOP ROM modules (`rom0:SIO2MAN` / `rom0:PADMAN` & `XSIO2MAN` / `XPADMAN`) identically.

- [ ] **Step 2: Write failing host unit tests for SIFRPC packet serialization & DualShock DMA buffer parsing**

Create `crates/runtime/ps2-io/tests/pad_sif_packets.rs`:
```rust
use ps2_io::pad::{PadButtons, PadState};
use ps2_io::pad_driver::{build_pad_init_payload, build_pad_open_payload, parse_pad_dma_frame};

#[test]
fn parses_dualshock_dma_ring_buffer_and_active_low_buttons() {
    let mut dma_slot = [0u8; 256];
    // Simulate pad_data_old / pad_data_new frame at slot 0: ok=0, mode=0x79, CROSS pressed (bit 14 clear)
    dma_slot[0] = 0; // ok
    dma_slot[1] = 0x79;
    let btns: u16 = !(PadButtons::CROSS.bits() | PadButtons::UP.bits());
    dma_slot[2..4].copy_from_slice(&btns.to_le_bytes());
    dma_slot[4..8].copy_from_slice(&[128, 128, 255, 0]); // right stick center, left stick full right-up

    let raw = parse_pad_dma_frame(&dma_slot).expect("valid frame");
    let mut state = PadState::new();
    state.update_from_raw(&raw);
    assert!(state.is_connected());
    assert!(state.is_down(PadButtons::CROSS));
    assert!(state.is_down(PadButtons::UP));
    assert!(state.left_stick()[0] > 0.95);
    assert!(state.left_stick()[1] < -0.95);
}

#[test]
fn pad_rpc_payloads_match_ps2sdk_alignment_and_cmd_ids() {
    let init_pkt = build_pad_init_payload(false, 0x0010_0000);
    assert_eq!(u32::from_le_bytes(init_pkt[0..4].try_into().unwrap()), 0x10); // PAD_RPCCMD_INIT
    let open_pkt = build_pad_open_payload(true, 0, 0, 0x0010_1000);
    assert_eq!(u32::from_le_bytes(open_pkt[0..4].try_into().unwrap()), 0x8000_0100); // PAD_RPCCMD_OPEN_OLD
}
```

- [ ] **Step 3: Run test to verify it fails**

Run: `cargo test -p ps2-io --test pad_sif_packets`
Expected: FAIL (`pad_driver` does not exist yet).

- [ ] **Step 4: Implement EE SIF syscalls, `sif_rpc.rs`, `pad_driver.rs`, and hook into `Ps2App`**

1. In `ps2-hal/src/syscall.rs`:
   - Add `AddDmacHandler` (`0x12`), `RemoveDmacHandler` (`0x13`), `_EnableDmac` (`0x16`), `_DisableDmac` (`0x17`), `sceSifDmaStat` (`0x76`), `sceSifSetDma` (`0x77`), `sceSifSetReg` (`0x79`), `sceSifGetReg` (`0x7A`), plus `to_uncached_ptr(addr: usize) -> usize` (`addr | 0x2000_0000`).
2. In `ps2-io/src/sif_rpc.rs`:
   - Implement static 64-byte aligned SIF0 receive ring buffer (`DMAC channel 5` handler registered via `AddDmacHandler(5, ...)` + `_EnableDmac(5)` + interrupts enabled cleanly).
   - Implement `sif_init_rpc()`, `sif_bind_rpc()` (with bounded retry loop checking `cd.server != 0`), `sif_call_rpc()` (DMA via `sceSifSetDma` + polling completion flag inside uncached mirror), and `sif_load_module("rom0:...")` via `SifServerId::LoadFile` (`0x8000_0006`).
3. In `ps2-io/src/pad_driver.rs`:
   - Try loading `rom0:XSIO2MAN` + `rom0:XPADMAN` (fallback to `rom0:SIO2MAN` + `rom0:PADMAN` if load returns `< 0`).
   - Bind to `PadManNew` (`0x8000_0100`) or `PadManOld` (`0x8000_010F`), call `PAD_RPCCMD_INIT`, allocate static `#[repr(C, align(64))]` DMA buffers for Port 0 & Port 1, call `padPortOpen`, select active frame `[0..1]` via uncached KSEG1 pointer, enable DualShock 2 analog mode automatically when connected, update `PadState`, and transmit rumble motors via `SET_ACTDIR` when changed.
   - Guard all hardware loops with bounded timeouts so an unplugged controller slot never hangs boot/frame loops.
4. In `ps2-engine/src/app.rs`:
   - Store `pad_driver: PadManDriver` inside `Ps2App`.
   - Call `pad_driver.init_hardware()` in `Ps2App::init()`.
   - Call `pad_driver.poll(&mut self.pad0, &mut self.pad1)` at top of `Ps2App::begin_frame()` so `just_pressed` / `down` / `just_released` / `stick_x` / `stick_y` work out of the box in every example (`engine-demo`, `text-and-hud`, `layers-2d-3d`, `assets-and-save`)!

- [ ] **Step 5: Run tests, clippy, and verify all examples build cleanly**

Run: `cargo test --workspace`
Run: `cargo clippy --workspace --all-targets -- -D warnings`
Run: `cargo run -p ps2-cli -- build crates/runtime/examples/text-and-hud/Cargo.toml`
Expected: All tests pass, zero warnings, all ELFs pass `ps2-elf-check`.

- [ ] **Step 6: Commit Task 3**

```bash
git add -A
git commit -m "feat(pad,sif): add pure-Rust SIFRPC, LoadFile, and DualShock 2 PADMAN driver"
```

---

### Task 4: Real Project Disk Persistence (`rps2.toml`, `.ps2scene` Round-Trip & `open_from_dir`)

**Files:**
- Modify: `crates/studio/studio-core/src/settings.rs` (`EeRamProfile`, `rps2.toml` settings)
- Modify: `crates/studio/studio-core/src/project.rs` (`SceneSnapshot::from_ps2scene_bytes`, `clear_to_empty`)
- Create: `crates/studio/studio-core/src/project_io.rs`
- Modify: `crates/studio/studio-core/src/lib.rs`
- Modify: `crates/studio/studio-core/src/memory_budget.rs` (`EeRamProfile` capacity)
- Modify: `crates/studio/studio-app/src/panels/memory_iso.rs` & `project_settings.rs`
- Test: `crates/studio/studio-core/tests/project_io_tests.rs`

**Interfaces:**
- Produces in `studio-core/src/settings.rs`:
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum EeRamProfile { Retail32Mb, DevKit64Mb, Tool128Mb }`
  - `ProjectSettings` gains `pub ee_ram_profile: EeRamProfile` and `pub template: String`.
- Produces in `studio-core/src/project.rs`:
  - `pub fn decode_ps2scene_bytes(bytes: &[u8]) -> Result<SceneSnapshot, ps2_formats::FormatError>`
- Produces in `studio-core/src/project_io.rs`:
  - `pub fn parse_rps2_toml(content: &str) -> Rps2ManifestConfig`
  - `pub fn serialize_rps2_toml(project: &StudioProject) -> String`
  - `pub fn open_project_from_dir(dir: &Path) -> Result<StudioProject, String>`
  - `pub fn save_project_to_disk(project: &StudioProject) -> Result<Vec<PathBuf>, String>`

- [ ] **Step 1: Write failing tests for project opening, empty pure-Rust crate handling, `rps2.toml` parsing, and `.ps2scene` round-trip**

Create `crates/studio/studio-core/tests/project_io_tests.rs`:
```rust
use std::fs;
use ps2_hal::gs_priv::Resolution;
use studio_core::project::StudioProject;
use studio_core::project_io::{open_project_from_dir, parse_rps2_toml, save_project_to_disk};
use studio_core::settings::EeRamProfile;

#[test]
fn parses_and_roundtrips_rps2_toml_including_128mb_ram_profile() {
    let toml = r#"[project]
name = "my_game"
template = "game-3d"
video_mode = "pal"
resolution = "640x512"
fb_16bit = true
flicker_filter = false
title_id = "SLES_500.01"
initial_scene = "Level_01"
ee_ram_mb = 128
"#;
    let cfg = parse_rps2_toml(toml);
    assert_eq!(cfg.name.as_deref(), Some("my_game"));
    assert_eq!(cfg.resolution, Resolution::Pal640x512);
    assert!(cfg.fb_16bit);
    assert!(!cfg.flicker_filter);
    assert_eq!(cfg.ee_ram_profile, EeRamProfile::Tool128Mb);
    assert_eq!(cfg.initial_scene, "Level_01");
}

#[test]
fn opening_pure_rust_project_without_scenes_returns_empty_scene_and_real_crate_name() {
    let dir = std::env::temp_dir().join("rustedps2_open_pure_rust_test");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"real_crate\"\nversion = \"0.1.0\"\n").unwrap();
    fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();

    let proj = open_project_from_dir(&dir).expect("open pure rust project");
    assert_eq!(proj.name, "real_crate");
    assert!(proj.scene.entities.is_empty(), "must never inject demo cubes into opened project");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn save_and_reopen_preserves_scenes_entities_names_scripts_and_128mb_profile() {
    let dir = std::env::temp_dir().join("rustedps2_roundtrip_proj_test");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"roundtrip_game\"\n").unwrap();

    let mut proj = StudioProject::new_empty(dir.join("Cargo.toml"), "roundtrip_game".into());
    proj.settings.ee_ram_profile = EeRamProfile::Tool128Mb;
    proj.add_cube_entity();
    proj.scene.entities[0].name = "Hero_Cube".into();
    proj.scene.entities[0].script_asset = Some("src/scripts/hero.rs".into());
    save_project_to_disk(&proj).expect("save to disk");

    let reopened = open_project_from_dir(&dir).expect("reopen");
    assert_eq!(reopened.settings.ee_ram_profile, EeRamProfile::Tool128Mb);
    assert_eq!(reopened.scene.entities.len(), 1);
    assert_eq!(reopened.scene.entities[0].name, "Hero_Cube");
    assert_eq!(reopened.scene.entities[0].script_asset.as_deref(), Some("src/scripts/hero.rs"));

    let _ = fs::remove_dir_all(&dir);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p studio-core --test project_io_tests`
Expected: FAIL (`project_io` & `EeRamProfile` undefined).

- [ ] **Step 3: Implement `EeRamProfile`, `decode_ps2scene_bytes`, and `project_io.rs`**

1. Add `EeRamProfile` (`Retail32Mb`, `DevKit64Mb`, `Tool128Mb`) with `.total_bytes()`, `.megabytes()`, `.label()` to `settings.rs` and include `ee_ram_profile` + `template` in `ProjectSettings`.
2. Update `memory_budget.rs` & `panels/memory_iso.rs` + `panels/project_settings.rs` so the Studio UI lets you pick `32 MB Retail / 64 MB / 128 MB DevKit-PCSX2`, persists `ee_ram_mb` in `rps2.toml`, and renders the EE RAM bar dynamically (`"128 MB EE RAM:"` instead of hardcoded `"32 MB EE RAM:"`).
3. Implement `decode_ps2scene_bytes` in `project.rs` using `ps2_formats::Ps2SceneHeader`, `Ps2SceneEntity`, `Ps2SceneLight`.
4. Implement `project_io.rs`:
   - Extracts `[package] name` from `Cargo.toml` cleanly (sharing or matching `ps2_cli::builder::parse_package_name_from_cargo_toml`).
   - Parses & serializes `rps2.toml` cleanly (resolution, video_mode, fb_16bit, flicker_filter, title_id, initial_scene, ee_ram_mb, collision_layers).
   - Saves binary scenes to `<project>/scenes/<SceneName>.ps2scene` + human-readable metadata sidecar `<project>/scenes/<SceneName>.meta.toml` (names, mesh/tex strings, script asset & params, light names) AND restores all scenes cleanly on `open_project_from_dir(dir)`!

- [ ] **Step 4: Run tests and clippy**

Run: `cargo test -p studio-core -p studio-app`
Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS, zero warnings.

- [ ] **Step 5: Commit Task 4**

```bash
git add -A
git commit -m "feat(studio-core): implement real project open/save, .ps2scene round-trip and 128MB RAM profile"
```

---

### Task 5: Rust-First Project Workflow, `.vscode` Auto-Setup & Built-in Studio Rust Code Editor

**Files:**
- Modify: `crates/tools/ps2-cli/src/scaffold.rs` (write full `rps2.toml`, `.vscode/settings.json`, scene-aware `build.rs`)
- Create: `crates/studio/studio-app/src/panels/code_editor.rs`
- Modify: `crates/studio/studio-app/src/panels/mod.rs`
- Modify: `crates/studio/studio-app/src/app.rs` (add `StudioTab::CodeEditor`, restore `last_project_dir` on boot via `open_project_from_dir`)
- Modify: `crates/studio/studio-app/src/commands.rs` (`OpenProjectFolder`, `SelectDemo`, `SaveScene`, `ExportNodeGraph` all use real disk project!)
- Test: `crates/studio/studio-app/src/panels/code_editor.rs` (unit tests) + `crates/tools/ps2-cli/tests/cli_contracts.rs`

**Interfaces:**
- Produces in `panels/code_editor.rs`:
  - `pub struct RustCodeEditorState` with `rescan(&mut self, project_root: &Path)`, `create_script(&mut self, root: &Path, name: &str) -> Result<PathBuf, String>`, `save_active(&mut self) -> Result<(), String>`
  - `pub fn show_code_editor(ui: &mut egui::Ui, project: &StudioProject, state: &mut RustCodeEditorState, logs: &mut Vec<String>)`

- [ ] **Step 1: Write failing tests for `.vscode/settings.json` scaffold & `RustCodeEditorState` scanning/saving**

1. Extend `crates/tools/ps2-cli/tests/cli_contracts.rs` asserting `scaffold_project` creates `Cargo.toml`, `rps2.toml`, `.vscode/settings.json` (containing `mipsel-sony-ps2-llvm.json`), and `src/main.rs`.
2. Add unit test in `code_editor.rs` verifying scanning discovers `src/main.rs` + `Cargo.toml` + `rps2.toml`, edits & writes cleanly, and `create_script("player_move")` creates `src/scripts/player_move.rs` using `#[ps2::script]`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p ps2-cli -p studio-app`
Expected: FAIL.

- [ ] **Step 3: Implement `scaffold.rs` updates, `code_editor.rs`, and wire `StudioApp` real project open/boot**

1. In `crates/tools/ps2-cli/src/scaffold.rs`:
   - Generate `.vscode/settings.json` pointing `rust-analyzer.cargo.target` to `"<sdk_slash>/toolchains/targets/mipsel-sony-ps2-llvm.json"`, `rust-analyzer.check.allTargets: false`, `rust-analyzer.cargo.buildScripts.enable: true`.
   - Enhance generated `build.rs` so if `scenes/*.ps2scene` exist, it also emits `OUT_DIR/rustedps2_scenes.rs` (`pub static SCENE_FILES: &[(&str, &[u8])]`) alongside `rustedps2_rpak.rs`.
   - Write complete `[project]` keys into `rps2.toml` (`resolution`, `fb_16bit`, `flicker_filter`, `initial_scene`, `ee_ram_mb`).
2. In `crates/studio/studio-app/src/panels/code_editor.rs`:
   - Scan `.rs` files under `src/`, plus `Cargo.toml`, `rps2.toml`, `build.rs` cleanly sorted.
   - Show left/top file list selector, monospace `TextEdit::multiline` with external-modification check, **`Save File`** (`Ctrl+S` when editor focused), **`Reload`**, **`+ New Script (.rs)`** (creates idiomatic `#[ps2::script]` Rust template under `src/scripts/`), and **`Open in VS Code`** / **`Open Folder`** button (`Command::new("code").arg(project_root)` with safe error log if `code` not on `PATH`).
   - Show clear helper notice explaining that game logic lives in `src/main.rs` & `src/scripts/` and compiles straight to the PS2 R5900 ELF.
3. In `crates/studio/studio-app/src/app.rs` & `commands.rs`:
   - Add `StudioTab::CodeEditor` to the center dock alongside `StudioTab::Viewport`.
   - On startup (`StudioApp::new()`): if `studio_cfg.last_project_dir` points to an existing folder with `Cargo.toml`, load it via `open_project_from_dir`; otherwise load `workspace_root/crates/runtime/examples/engine-demo` from disk (NO hardcoded fake entities diverging from disk!).
   - On `open_project_dir(&dir)` (shared helper called by `OpenProjectFolder`, `SelectDemo`, AND `New Project...` after scaffold!):
     1. Calls `open_project_from_dir(&dir)`.
     2. Replaces `self.project`, resets `selected_entity` (`(!entities.is_empty()).then_some(0)`), `selected_light = None`, `inspector_undo_pending = None`, `viewport = ViewportState::default()`, `asset_preview.clear()`.
     3. Calls `self.cook_ui.rescan(&dir)` and `self.code_editor.rescan(&dir)`.
     4. Updates `studio_cfg.last_project_dir` and saves `studio.cfg`.
   - On `SaveScene` (`Ctrl+S`): calls `save_project_to_disk(&self.project)` so `rps2.toml` + `scenes/*.ps2scene` + `.meta.toml` all persist cleanly on disk!
   - On `SaveNodeGraph`: exports to `src/scene_logic.rs` (instead of ignored `target/scene_logic.rs`) and refreshes `code_editor` so the developer can wire `mod scene_logic;` directly into `src/main.rs`.

- [ ] **Step 4: Run tests and clippy**

Run: `cargo test --workspace`
Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS, zero warnings.

- [ ] **Step 5: Commit Task 5**

```bash
git add -A
git commit -m "feat(studio): open real Rust projects from disk, add Rust Code tab and VS Code setup"
```

---

### Task 6: Detached PCSX2 Launch, PINE Auto-Telemetry & Remaining Studio UI Bug Fixes

**Files:**
- Modify: `crates/tools/ps2-cli/src/runner.rs` (`spawn_in_emulator` vs blocking `run_in_emulator`)
- Modify: `crates/studio/studio-app/src/commands.rs` (use detached launch so Studio buttons stay responsive!)
- Modify: `crates/studio/studio-app/src/menu_toolbar.rs` (clean Example vs Open Project toolbar controls)
- Modify: `crates/studio/studio-app/src/panels/scene_graph.rs` (allow Delete Light, empty pure-Rust helper message)
- Modify: `crates/studio/studio-app/src/viewport/mod.rs` (click-empty deselect, screen-projected pick radius, pause spin while dragging gizmo, project/RAM badge)
- Test: `crates/studio/studio-app/tests/studio_ui_regression_tests.rs` (or `studio-app` unit tests)

**Interfaces:**
- Produces in `ps2-cli/src/runner.rs`:
  - `pub fn spawn_in_emulator(manifest: &Path, pcsx2_override: Option<&Path>, release: bool) -> Result<String, String>` (returns ELF summary and spawns PCSX2 non-blocking)
  - Keeps `pub fn run_in_emulator(...)` blocking for CLI usage.

- [ ] **Step 1: Write failing tests for Studio UI regressions & runner API**

Add tests verifying:
1. Switching/opening a pure-Rust project clears previous entity selection, clears `asset_preview`, and resets `viewport` cleanly.
2. Deleting the selected light works cleanly in `StudioProject::remove_light(idx)`.
3. Selecting an entity vs clicking empty viewport handles selection transitions without stale indices.

- [ ] **Step 2: Run test to verify failure**

Run: `cargo test -p studio-core -p studio-app`
Expected: FAIL (`remove_light` / `spawn_in_emulator` undefined).

- [ ] **Step 3: Implement detached PCSX2 launch & UI control fixes**

1. In `ps2-cli/src/runner.rs`: extract shared helper `prepare_emulator_launch(...) -> Result<(BuildArtifact, PathBuf), String>`, keep `run_in_emulator` calling `.status()`, add `spawn_in_emulator` calling `.spawn()` so Studio doesn't lock `build_busy = true` while PCSX2 stays open!
2. In `commands.rs`: switch `run_pcsx2_task` to `spawn_in_emulator`, freeing all Studio buttons immediately once PCSX2 starts.
3. In `studio-core/src/project.rs` + `scene_graph.rs`: add `remove_light(index) -> bool`, show `Delete` button when either an entity OR light is selected, and display helpful empty-state text (`"Pure-Rust crate or blank scene. Click + Cube to compose a .ps2scene, or edit src/main.rs."`) when `entities.is_empty()`.
4. In `viewport/mod.rs`:
   - Pause entity preview spin whenever `state.active_gizmo_axis.is_some()` so `[W]/[E]/[R]` gizmo dragging aligns cleanly.
   - When clicking inside the viewport not consumed by gizmo: pick entity within projected bounding radius (`clamp(28.0..84.0)`) or clear `*selected_entity = None` if clicking empty space.
   - Show pure-Rust / scene status + EE RAM profile (`32MB` / `128MB`) cleanly in the Safe Frame HUD string.
5. In `menu_toolbar.rs`: fix toolbar selector label from hardcoded demo dropdown so it clearly marks workspace examples (`Examples -> ...`) while preserving the active opened external project name (`project.name`), plus `File -> Save Project & Scenes (Ctrl+S)`.

- [ ] **Step 4: Run tests & clippy**

Run: `cargo test --workspace`
Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS, zero warnings.

- [ ] **Step 5: Commit Task 6**

```bash
git add -A
git commit -m "fix(studio,cli): detach PCSX2 launch, fix light delete/viewport picking and project toolbar"
```

---

### Task 7: Pyrite64-Inspired Studio UI Overhaul (`Launcher Hub`, `Slate Theme`, `Files` Card Grid, `Object`/`Asset` Component Cards & `Layers`)

**Files:**
- Create: `crates/studio/studio-app/src/theme.rs` (Pyrite64 `src/editor/imgui/theme.cpp` palette & spacing in `egui`)
- Create: `crates/studio/studio-app/src/panels/launcher.rs` (Pyrite64 `launcher.cpp` start hub with `Create Project`, `Open Project`, `Toolchain`, Recent Projects & Examples)
- Create: `crates/studio/studio-app/src/panels/layers_panel.rs` (Pyrite64 `Layers` tab: `L0..L7` name, visibility, depth/blend preset cards)
- Modify: `crates/studio/studio-app/src/main.rs` (apply `theme::configure_pyrite_theme`)
- Modify: `crates/studio/studio-app/src/config.rs` (`recent_projects: Vec<String>`, `reopen_last_project: bool`)
- Modify: `crates/studio/studio-app/src/app.rs` (`StudioMode::Launcher | Editor`, Pyrite64 4-zone dock: Left `Graph|Scene|Layers`, Center `3D-Viewport|Rust Code|Node Graph`, Right `Object|Asset|Memory & ISO`, Bottom `Files|Log`)
- Modify: `crates/studio/studio-app/src/menu_toolbar.rs` (`Project | Edit | Build | View` clean Pyrite64 top bar + `Close to Launcher`)
- Modify: `crates/studio/studio-app/src/panels/assets.rs` (Pyrite64 `assetsBrowser.cpp` layout: left category rail `Scenes | Assets | Scripts | Cooked` + right visual thumbnail card grid)
- Modify: `crates/studio/studio-app/src/panels/inspector.rs` (Pyrite64 collapsible sections `Transform | Model | Collision-Body (L0..L7 Read/Mask grid) | Code (.rs)`, `+ Add Component` menu & dedicated `Asset` tab)
- Modify: `crates/studio/studio-app/src/panels/scene_graph.rs` (Pyrite64 tree hierarchy + right-aligned visibility checkboxes)
- Modify: `crates/studio/studio-app/src/viewport/mod.rs` (top-right XYZ orientation axis widget matching Pyrite64 viewport)
- Test: `crates/studio/studio-app/tests/pyrite_ui_state_tests.rs`

**Interfaces:**
- Produces in `theme.rs`:
  - `pub fn configure_pyrite_theme(ctx: &egui::Context)`
  - `pub fn section_card(ui: &mut egui::Ui, title: &str, default_open: bool, body: impl FnOnce(&mut egui::Ui))`
- Produces in `panels/launcher.rs`:
  - `pub enum LauncherAction { CreateProject, OpenProject, OpenDir(PathBuf), OpenToolchain }`
  - `pub fn show_launcher_hub(ctx: &egui::Context, cfg: &StudioConfig, workspace_root: &Path, pcsx2_path: &str) -> Option<LauncherAction>`
- Produces in `panels/layers_panel.rs`:
  - `pub fn show_layers_panel(ui: &mut egui::Ui, project: &mut StudioProject)`

- [ ] **Step 1: Write failing tests for Launcher/Recent Projects config & Pyrite UI state transitions**

Create `crates/studio/studio-app/tests/pyrite_ui_state_tests.rs` (or test module in `studio-app`):
```rust
#[test]
fn recent_projects_deduplicates_and_caps_list_at_8() {
    let mut cfg = StudioConfig::default();
    for i in 0..10 {
        cfg.record_recent_project(format!("F:/PS2/Game_{i}"));
    }
    assert_eq!(cfg.recent_projects.len(), 8);
    assert_eq!(cfg.recent_projects[0], "F:/PS2/Game_9");
    cfg.record_recent_project("F:/PS2/Game_5");
    assert_eq!(cfg.recent_projects[0], "F:/PS2/Game_5");
    assert_eq!(cfg.recent_projects.len(), 8);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p studio-app`
Expected: FAIL (`record_recent_project` undefined).

- [ ] **Step 3: Implement Pyrite64 Launcher, Dark Slate Theme & Panel Upgrades**

1. Create `theme.rs`: matte charcoal palette (`window_fill: #181A1F`, `panel_fill: #1C1E24`, `faint_bg_color: #22252C`, `inactive widget: #282C34`, `selection: #35588A`, neutral text `#E6E8EC`, `3px` rounding, clean collapsible card header helper).
2. Create `panels/launcher.rs`: centered vector PS2 disc/Memory-Card emblem + `"RustedPS2"` wordmark, 3 interactive Pyrite64-style launcher cards (`Create Project`, `Open Project`, `Toolchain` Doctor modal), plus clickable **"Recent Projects & SDK Examples"** list below so Studio NEVER drops into unrequested fake demo cubes!
3. Create `panels/layers_panel.rs`: renders the 8 layers (`L0:Background..L7:Debug`) with editable names, viewport visibility switches, and GS render pipeline summary (`Z-Test`, `Z-Write`, `Blending`).
4. Upgrade `panels/assets.rs`: split horizontally into Pyrite64's left category rail (`Scenes`, `Assets`, `Scripts`, `Cooked / All`) + right responsive thumbnail grid (`96x96` preview cards using `AssetPreviewCache` / decoded `.ps2tex`/`.png`/`.ps2font` thumbnails cached cleanly without per-frame disk I/O!), single-click selects Asset preview or `.rs` script, double-click opens `.rs` in `Rust Code` tab or `.ps2scene` in Viewport!
5. Upgrade `panels/inspector.rs`: separate **`Object`** view (Pyrite64 collapsible component sections `Transform`, `Model`, `Collision-Body` with 8-bit Layer & Mask checkbox row, `Code` component with `.rs` picker & args, and **`+ Add Component`** popup menu) from the dedicated **`Asset`** tab (no longer hijacks entity editing when clicking assets!).
6. Upgrade `panels/scene_graph.rs` & `viewport/mod.rs`: clean hierarchy tree with right-side visibility checkboxes matching Pyrite64's `Graph` tab, plus compact top-right RGB **X/Y/Z orientation gizmo** matching Pyrite64's `3D-Viewport`.
7. Wire `StudioMode::Launcher | Editor` cleanly in `app.rs` & `menu_toolbar.rs` (`Project -> Close Project` returns cleanly to Launcher Hub).

- [ ] **Step 4: Final Full-Workspace & Hardware/PCSX2 Verification**

Run:
1. `cargo test --workspace`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo build --release -p studio-app -p ps2-cli`
4. Verify all 6 MIPS examples compile & pass `ps2-elf-check`:
   `engine-demo`, `text-and-hud`, `layers-2d-3d`, `assets-and-save`, `cube-3d`, `hello-ps2`
5. Smoke test in PCSX2 + Studio:
   - Launch `engine-demo` -> confirm all 3 cubes render cleanly with zero inside-out/overlapping face artifacts, controller D-Pad/Select/Start buttons respond immediately, and 128 MB PCSX2 mode displays ~`129xxx KB` (`128 MB`) instead of `32 MB`.
   - Launch `text-and-hud` -> confirm D-Pad menu + `Cross` toggles themes/resolutions/16-bit mode.
   - Launch Studio -> verify Pyrite64 Launcher Hub opens cleanly, create/open real Rust project, browse `Files` thumbnail cards, inspect `Object` components, edit `src/main.rs` in `Rust Code`, save, Cook & Run cleanly with Studio staying responsive while PCSX2 runs.

- [ ] **Step 5: Commit Task 7**

```bash
git add -A
git commit -m "feat(studio): add Pyrite64-inspired Launcher Hub, dark slate theme, Files card grid & modular inspector"
```
