# Changelog

All notable changes to **RustedPS2** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and adheres to [Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-20

Initial public release of **RustedPS2**, a pure-Rust (`#![no_std]`) PlayStation 2 SDK and game engine.

### Added
- **Modular workspace (17 crates):** `ps2`, `ps2-macros`, `ps2-engine`, `ps2-gs`, `ps2-vu`, `ps2-dma`, `ps2-hal`, `ps2-io`, `ps2-iop`, `ps2-irx`, `ps2-net`, `ps2-tls`, `ps2-formats`, `ps2-cooker`, `ps2-elf-check`, `ps2-debug-bridge`, and `ps2-cli` (`rps2`).
- **7 native Rust IOP IRX drivers (`iop/`):** `rps2-core`, `rps2-dev9`, `rps2-smap`, `rps2-ata`, `rps2-usb`, `rps2-audio`, and `rps2-ips`.
- **2D/3D Engine (GS + VU1):** `Draw::batch`, `Sprite`, `TileMap`, `RenderTarget`, UTF-8 PT-BR fonts (`.ps2font`), 22 video modes (`240p`–`1080i`), GS Fog, 4 dynamic lights, `FollowCamera`, AABB physics, and VU1 assembler (`VuProgramBuilder`).
- **Real SPU2 Audio:** Zero-alloc PCM synthesizer (`Synth`), `.vag` ADPCM sound effects (`Sfx`), and background streaming for `.wav`, `.ads`, and `.vag` (`Music`) via `rps2-audio.irx` AutoDMA with `CriticalBorrowCell` and automatic per-frame pumping inside `advance_frame()`.
- **Real Video & Media Player:** `.ps2vid` and `.avi` (MJPEG + PCM) demuxers, `rps2 cook-video` (`ffmpeg` transcoding), and `examples/ps2-media-player`.
- **Native Networking & HTTPS TLS 1.3:** Pure-Rust `#![no_std]` TCP/IP stack (`ps2-net`), TLS 1.3 client (`ps2-tls`: X25519, ChaCha20-Poly1305, AES-128-GCM, SHA-256, X.509 SAN/CN), `Http`, `HtmlDocument`, `json`, and runtime `PNG`/`JPEG`/`BMP`/`TGA` decoding.
- **13 Complete Examples:** `hello-ps2`, `cube-3d`, `engine-demo`, `cube-clicker`, `cube-jumper`, `dino-runner`, `pad-tester`, `iop-tester`, `file-manager`, `raytracer-room`, `ps2-browser`, `ps2-chat` (E2EE + configurable Python backend), and `ps2-media-player`.
- **Documentation:** Modular topic-by-topic Rust guides in `docs/` (`getting-started`, `basics-and-input`, `2d-sprites-and-text`, `3d-and-physics`, `audio-and-video`, `saves-files-and-net`, and `debug-and-hardware`).
- **Dual Licensing:** `LICENSE-MIT` and `LICENSE-APACHE` (`MIT OR Apache-2.0`), with bundled PS2SDK IRX modules under AFL-2.0 documented in `toolchains/irx/README.md`.
