# Changelog

Todas as mudanças relevantes do **RustedPS2** são registradas neste arquivo.

O formato é baseado em [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/) e segue [Semantic Versioning](https://semver.org/lang/pt-BR/).

## [0.1.0] - 2026-12-20

Lançamento inicial público do SDK **RustedPS2** em Rust puro (`#![no_std]`) para PlayStation 2.

### Adicionado
- **Workspace modular (17 crates):** `ps2`, `ps2-macros`, `ps2-engine`, `ps2-gs`, `ps2-vu`, `ps2-dma`, `ps2-hal`, `ps2-io`, `ps2-iop`, `ps2-irx`, `ps2-net`, `ps2-tls`, `ps2-formats`, `ps2-cooker`, `ps2-elf-check`, `ps2-debug-bridge` e `ps2-cli` (`rps2`).
- **7 drivers IOP nativos em Rust (`iop/`):** `rps2-core`, `rps2-dev9`, `rps2-smap`, `rps2-ata`, `rps2-usb`, `rps2-audio` e `rps2-ips`.
- **Motor 2D/3D acelerado (GS + VU1):** `Draw::batch`, `Sprite`, `TileMap`, `RenderTarget`, fontes UTF-8 PT-BR (`.ps2font`), 22 modos de vídeo (`240p`–`1080i`), Fog GS, 4 luzes dinâmicas, `FollowCamera`, física AABB e assembler VU1 (`VuProgramBuilder`).
- **Áudio real SPU2:** Sintetizador PCM zero-alloc (`Synth`), efeitos `.vag` ADPCM (`Sfx`), streaming background de `.wav`, `.ads` e `.vag` (`Music`) via `rps2-audio.irx` AutoDMA com `CriticalBorrowCell` e pump automático em `advance_frame()`.
- **Vídeo real & Media Player:** Demuxers `.ps2vid` (MJPEG/PCM) e `.avi` (MJPEG/PCM), comando `rps2 cook-video` (via `ffmpeg`) e exemplo `examples/ps2-media-player`.
- **Internet nativa & HTTPS TLS 1.3:** Pilha TCP/IP `#![no_std]` (`ps2-net`), cliente TLS 1.3 (`ps2-tls`: X25519, ChaCha20-Poly1305, AES-128-GCM, SHA-256, X.509 SAN/CN), `Http`, `HtmlDocument`, `json` e decodificador runtime `PNG`/`JPEG`/`BMP`/`TGA`.
- **13 exemplos completos:** `hello-ps2`, `cube-3d`, `engine-demo`, `cube-clicker`, `cube-jumper`, `dino-runner`, `pad-tester`, `iop-tester`, `file-manager`, `raytracer-room`, `ps2-browser`, `ps2-chat` (E2EE + servidor Python configurável) e `ps2-media-player`.
- **Documentação oficial:** Referência modular completa em `docs/api/` (16 módulos), `docs/getting-started.md`, `docs/architecture.md`, `docs/examples-cookbook.md` e `CONSTRAINTS.md`.
- **Licença dupla:** `LICENSE-MIT` e `LICENSE-APACHE` (`MIT OR Apache-2.0`), com IRXs redistribuídos do PS2SDK sob AFL-2.0 documentados em `toolchains/irx/README.md`.
