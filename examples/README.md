# Exemplos — RustedPS2 SDK

Todos os **13 projetos** em `examples/` compilam em Rust puro `#![no_std]` para MIPS R5900 (`mipsel-sony-ps2-llvm`) e são validados automaticamente por `rps2 verify`.

Para compilar e abrir qualquer exemplo no PCSX2 direto da raiz do repositório:

```powershell
rps2 run examples/<nome> --release
```

---

## 🎮 Jogos Completos

| Exemplo | Descrição | Destaques Técnicos |
|---|---|---|
| **[cube-jumper](cube-jumper/)** | Plataforma 3D multi-fase (3 fases) com salto duplo, dash, trampolins, blocos magmáticos e medalhas. | Arquitetura modular (`src/levels/`, `src/models/`), 10 texturas `128×128` `PSMT8`, Totens de Checkpoint 3D, Altar da Meta, Fog GS, áudio `Synth`, Memory Card (`SaveSlot` + ícone 3D `cube_jumper.ico`). |
| **[dino-runner](dino-runner/)** | Endless runner 2D fiel ao Google Chrome Dino (`offline.js`). | Atlas white-ink com inversão Dia/Noite real no GS, 7 fases da Lua, colisão multi-hitbox do Chromium, som 8-bit SPU2 (`Synth`), menu inicial minimalista (`Iniciar`/`Configurações`/`Sair`) e ícone 3D voxel do T-Rex (`dino.ico`) no Memory Card. |
| **[cube-clicker](cube-clicker/)** | Jogo incremental estilo Cookie Clicker inspirado no visual do PS2 OSDSYS. | Cubo translúcido 3D, orbes orbitais, loja, conquistas e áudio sintetizado nativo via `Synth`. |

---

## 🧊 3D, Gráficos & Engine

| Exemplo | Descrição | Destaques Técnicos |
|---|---|---|
| **[engine-demo](engine-demo/)** | Vitrine interativa das funcionalidades 2D/3D do motor. | Primitivas 3D, materiais, fog, luz pontual, sombras, `ps2::physics`, `FollowCamera`, `RenderTarget` PIP, `UiMenu`, `Synth`, `SaveSlot` e `Debug` 3D. |
| **[cube-3d](cube-3d/)** | Cena 3D leve com câmera orbital e iluminação direcional. | VU1/GS, `Entity` fluente e rotação suave em 60 FPS. |
| **[raytracer-room](raytracer-room/)** | Raytracer em tempo real renderizado na CPU Emotion Engine. | Escrita direta em textura dinâmica `PSMCT32` na VRAM do GS. |

---

## 🛠️ Sistema, I/O, Drivers IOP & Internet

| Exemplo | Descrição | Destaques Técnicos |
|---|---|---|
| **[ps2-browser](ps2-browser/)** | Navegador web nativo para PlayStation 2. | **HTTPS TLS 1.3** (`ps2-tls`), pilha TCP/IP `ps2-net`, DNS cache, cookies, abas, links clicáveis, `HtmlDocument` e imagens inline (`PNG`/`JPEG`/`BMP`/`TGA`). |
| **[file-manager](file-manager/)** | Explorador de arquivos para todos os dispositivos do PS2. | `host:`, `mc0:`, `mc1:`, `mass:` (USB), `hdd0:`/`pfs0:` e `cdrom0:`. |
| **[iop-tester](iop-tester/)** | Suíte de diagnóstico ao vivo dos 7 drivers IRX nativos em Rust. | Testa `rps2-core`, `rps2-dev9`, `rps2-smap`, `rps2-ata`, `rps2-usb` e `rps2-audio`. |
| **[ps2-chat](ps2-chat/)** | Chat TCP E2EE (ChaCha20-Poly1305) + login Ed25519 sem senha no banco + cofre no MC vinculado ao MAC. | `ps2::net`, `ps2-tls`, `SaveSlot`, `Synth` (SPU2), sprites pixel-art, fonte `.ps2font` PT-BR, servidor Python configurável (`commands.json`). |
| **[ps2-media-player](ps2-media-player/)** | Player de áudio real (`.wav`, `.ads`, `.vag`) e vídeo (`.ps2vid`, `.avi` MJPEG + PCM sincronizado). | `Music` (SPU2 AutoDMA), `Ps2VidDemuxer`, `AviDemuxer`, `rps2 cook-video` (`.mp4` → `.ps2vid`), tela cheia e seek. |
| **[pad-tester](pad-tester/)** | Visualizador completo de controles DualShock 2. | Botões digitais, analógicos com deadzone, pressão `0..=255` e motores de vibração. |
| **[hello-ps2](hello-ps2/)** | Aplicação mínima de 12 linhas. | `#[ps2::main]`, texto formatado, FPS e telemetria de EE RAM / GS VRAM. |
