# Phase 4 & 5 Implementation Plan — `ps2-debug-bridge` & **RustedPS2 Studio** (Pyrite64-Inspired GUI)

**Goal:** Deliver the desktop visual editor (**RustedPS2 Studio**) inspired by Pyrite64 (`egui`/`eframe` + `egui_dock` + `egui-snarl`), backed by headless testable crates (`studio-core` and `ps2-debug-bridge`) that share the exact `.ps2scene` binary contract with `ps2-engine` and connect live to PCSX2 via PINE IPC (`TCP 28011`).

**Crates & Module Separation (Zero Monoliths):**
1. `crates/tools/ps2-debug-bridge`: Pure-Rust PCSX2 PINE IPC wire protocol (`TCP 127.0.0.1:28011`, opcodes `0x00..0x0F`, `Read8/16/32/64`, `Write8/16/32/64`, `Version`, `Title`, `GameId`, `Uuid`, `Status`) verified via real loopback TCP tests.
2. `crates/studio/studio-core`: Headless Studio state (`StudioProject`, Undo/Redo, `.ps2scene` binary export verified directly against `ps2_engine::ecs::World::load_scene_bytes`, 4 MB GS VRAM simulator backed by `ps2_gs::vram::VramAllocator`, and Visual Node Graph -> `#![no_std]` Rust code generator).
3. `crates/studio/studio-app` (`rustedps2-studio` desktop GUI):
   - `main.rs` + `app.rs`: `eframe 0.32` (`wgpu`) + `egui_dock 0.17` workspace shell, Pyrite64-style toolbar (`Build ELF`, `Build & Run PCSX2`, `Export ISO`, `Export .ps2scene`, `New Project`), async build worker.
   - `viewport.rs`: Interactive 3D PS2-Fidelity Viewport (orbital camera, XYZ 3D gizmos, Gouraud shading, 16-bit PS2 color quantization + wireframe toggle, 640x448 NTSC frame guide).
   - `panels.rs`: Scene Hierarchy, Typed Inspector, Asset Browser + 1-click `ps2-cooker` actions, Console & Toolchain Doctor.
   - `vram_panel.rs`: Interactive 512-page 4 MB GS VRAM Map + EE/Scratchpad/VU1/SPU2 meters + live PCSX2 PINE IPC telemetry panel.
   - `nodegraph_panel.rs`: Interactive `egui-snarl 0.8` visual Node Graph with live Rust codegen preview & file export.
