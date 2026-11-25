# Phase 2 Implementation Plan — Offline Asset Cooker (`ps2-cooker`), `.rpak` Packer & Bootable PS2 `.iso` Builder

**Goal:** Deliver a 100% pure-Rust offline asset cooking pipeline transforming Blender `.glb`/`.gltf` meshes, `.png` textures, and `.wav` audio into DMA-ready PS2 binary assets (`.ps2mesh`, `.ps2tex`, `.vag`), DVD-aligned `.rpak` archives, and bootable PlayStation 2 ISO9660 disc images (`SYSTEM.CNF` + ELF + assets), integrated directly into `rps2`.

**Architecture:** Extend `#![no_std]` `ps2-formats` with shared binary records (`Ps2VertexPacked`, `Ps2VuChunkDesc`, `RpakEntry`, `fnv1a_64`). Implement `crates/tools/ps2-cooker` with focused single-responsibility modules (`texture.rs`, `mesh.rs`, `audio.rs`, `rpak.rs`, `iso.rs`) reusing `ps2_gs::swizzle` directly (zero duplicated swizzle logic). Expose all cooking and ISO packaging commands via `ps2-cli` (`rps2`).

**Tech Stack:** Pure Rust (`gltf 1.4`, `image 0.25` PNG/BMP/TGA/JPEG, `hound 3.5`), zero C/C++ build dependencies.

**Spec:** Master Plan `rustedps2_master_plan.md` (Phase 2).

## Review Focus
1. **Zero-Copy Shared Binary Alignment:** `Ps2VertexPacked`, `Ps2VuChunkDesc`, and `RpakEntry` must be 16-byte aligned (or exact 16-byte multiples) and round-trip identically between PC cooker and `#![no_std]` PS2 runtime.
2. **PSMT8/PSMT4 Texture Quantization & Swizzling:** Median-cut CLUT quantization must clamp GS alpha to `[0, 0x80]`, enforce power-of-two dimensions (`16..=1024`), and apply verified `ps2_gs::swizzle::swizzle_psmt8_to_psmct32`.
3. **VU1 Mesh Chunking & Stripification:** `stripify_with_adc` must preserve every triangle accurately and split meshes into VU1-safe chunks (≤ 80 vertices per chunk) with accurate bounding spheres.
4. **Sony SPU2 ADPCM `.vag` Fidelity:** 5-filter predictor encoder must achieve 4:1 compression, emit valid 48-byte big-endian `"VAGp"` header + 16-byte blocks with end flags, and decode back cleanly (> 25 dB SNR on test sine wave).
5. **Bootable PS2 ISO9660 Validity:** Generated `.iso` must contain valid `CD001` PVD at sector 16, terminator at sector 17, valid path tables, uppercase `;1` root entries, `SYSTEM.CNF` pointing to `cdrom0:\<ELF>;1`, and byte-identical recovery of embedded ELF & `.rpak` files.

---

### Task 1: Extend `ps2-formats` with Shared Records (`vertex.rs`, `rpak.rs`)
### Task 2: `ps2-cooker` Texture Pipeline (`texture.rs` — Median-Cut CLUT + Swizzle + `.ps2tex`)
### Task 3: `ps2-cooker` Mesh Pipeline (`mesh.rs` — glTF/GLB + ADC Stripifier + VU1 Chunker + `.ps2mesh`)
### Task 4: `ps2-cooker` Audio Pipeline (`audio.rs` — Sony SPU2 4-bit ADPCM `.vag` Encoder & Decoder)
### Task 5: `ps2-cooker` Archive & Disc Builder (`rpak.rs` — 2048B-aligned `.rpak`; `iso.rs` — Bootable PS2 ISO9660 + `SYSTEM.CNF`)
### Task 6: Integrate `cook-tex`, `cook-mesh`, `cook-audio`, `pack`, `iso` into `ps2-cli` (`rps2`) and build verified `cube-3d.iso`
