# Arquitetura e Hardware do PlayStation 2 no RustedPS2

O RustedPS2 foi projetado em camadas estritamente separadas (*Separation of Concerns*), todas `#![no_std]` e compatíveis tanto com compilação cruzada para o **MIPS R5900 (`mipsel-sony-ps2-llvm`)** quanto com testes unitários no **host PC** (`cargo test --workspace`).

---

## 1. Camadas dos 17 Crates + 7 IRXs Nativos (`iop/rps2-*`)

```mermaid
flowchart TD
    APP["Seu Jogo / App (use ps2::prelude::* + #[ps2::main])"]
    APP --> PS2["ps2 (Fachada ergonômica)"]
    APP --> MACROS["ps2-macros (#[ps2::main], embed_*_irx!)"]

    PS2 --> ENGINE["ps2-engine (Ps2App, 2D/3D, Física, UiMenu, Synth, RenderTarget, HTML, PNG/JPEG)"]
    PS2 --> TLS["ps2-tls (RFC 8446 TLS 1.3 puro #![no_std]: X25519, ChaCha20, AES-GCM, X.509)"]
    PS2 --> IO["ps2-io (SIF RPC: Pad/Mtap, FILEIO, FILEXIO, USB, HDD, MC, AUDSRV, RTC, IPU, Net, HTTP, DNS, JSON)"]
    IO --> NET["ps2-net (TCP/IP nativo no EE: Ethernet, ARP, IPv4, DHCP, ICMP, UDP, TCP)"]

    ENGINE --> GS["ps2-gs (VRAM 4MB, LRU Pool, Swizzle, TEX0/ALPHA)"]
    ENGINE --> VU["ps2-vu (Vec2/Vec3/Quat/Mat4/Vec4, COP1 Trig, VU1 Shader3D, VuProgramBuilder)"]
    ENGINE --> IO

    GS --> DMA["ps2-dma (DMA Chains CNT/REF/END, VIF0/VIF1/GIF)"]
    VU --> DMA
    IO --> HAL["ps2-hal (EE R5900 MMIO, Syscalls, Crash Handlers, Timers, Threads, CRTC)"]
    DMA --> HAL

    HAL --> FMT["ps2-formats (Rgba32, Qword, .rpak, .ps2tex, .ps2mesh, .ps2font)"]
    ENGINE --> FMT
    IO --> FMT

    IOP["7 IRXs Nativos em Rust (iop/rps2-* sobre ps2-iop + ps2-irx)"] -.-> IO
    CLI["Ferramentas Host: ps2-cli (rps2) · ps2-cooker · ps2-elf-check · ps2-debug-bridge"] -.-> FMT
```

---

## 2. Mapa de Memória do PlayStation 2

Compreender onde cada recurso vive evita estouro de stack, fragmentação de VRAM e quedas de FPS:

| Região | Endereço / Tamanho | Uso no RustedPS2 |
|---|---|---|
| **EE Main RAM** | `0x0010_0000` · **32 MB** | Código ELF, dados estáticos, buffers HTTP/HTML, cache de áudio, stack principal e `PANIC_STACK` dedicada. |
| **EE Scratchpad (SPR)** | `0x7000_0000` · **16 KB** | Memória SRAM on-chip de latência mínima (1 ciclo). Ideal para `ParticleEmitter<256>` (`init_scratchpad_emitter`) e buffers temporários quentes. |
| **GS eDRAM (VRAM)** | Privada ao GS · **4 MB** | Framebuffer A + Framebuffer B (double buffering), Z-Buffer, fontes, texturas, `RenderTarget`s e CLUTs (paletas). |
| **VU1 Micro / Data Mem** | `16 KB` código + `16 KB` dados | Microprogramas VLIW (`vu1_shader3d` ou `VuProgramBuilder`), matrizes MVP, luzes e batches de vértices enviados via VIF1. |
| **IOP RAM** | Co-processador I/O · **2 MB** | Drivers `.irx` (DualShock, Memory Card, USB, HDD, Rede `SMAP`/`PS2IP`/`PS2IPS`, `AUDSRV`). Comunicada via barramento **SIF DMA / SIF RPC**. |
| **SPU2 RAM** | Privada ao SPU2 · **2 MB** | Amostras ADPCM `.vag` (48 canais de hardware) e ring buffer PCM de streaming `.wav`. |

### Quanto sobra de VRAM por modo de vídeo?
A VRAM total é sempre **4.096 KB (4 MB)**. Escolher a resolução e profundidade certas muda drasticamente o espaço livre para texturas:

| Resolução | Profundidade | Framebuffers (2×) + Z-Buffer | VRAM livre aprox. para texturas |
|---|---|---|---|
| `320×240` (`240p`) | 32-bit | ~960 KB | **~3,1 MB** |
| `640×448` (`480i`/`480p`) | 32-bit | ~2.900 KB | **~1,1 MB** |
| `640×448` (`480i`/`480p`) | **16-bit** (`depth = 16`) | ~1.450 KB | **~2,6 MB** |
| `640×360` (`720p` 2×2) | 32-bit | ~2.300 KB | **~1,7 MB** |
| `960×540` (`1080i`) | **16-bit** (automático) | ~2.700 KB | **~1,3 MB** |

> **Dica:** Para liberar espaço ao trocar de fase ou resolução, use `compact_vram()` ou um `VramBlockPool` com política LRU.

---

## 3. Pipeline de Renderização por Frame

A cada iteração de `while next_frame() { ... }`:

1. **Início do frame:** Atualiza delta-time (`dt()`), contador de FPS (`fps()`), lê os controles DualShock 2 (botões, analógicos, pressão `0..=255`) e verifica o atalho do `Debug::toggle_on(...)`.
2. **Lógica do jogo/app:** Suas chamadas `draw_rect`, `Draw::*`, `Sprite`, `text!`, `draw_scene`, `draw_model`, `Render3d::*` acumulam comandos (ou enfileiram nas camadas `Layer::0..=7` quando `enable_layers(true)` está ativo).
3. **Submissão DMA / VIF1 / GIF:**
   - **2D e UI:** Empacotados diretamente em `GifPacket` (PATH3 via DMAC Ch2 → GIF → GS) com cache de estado (`TEX0`, `ALPHA_1`, `CLAMP_1`) para minimizar trocas de registrador.
   - **3D:** Matrizes MVP, luzes e vértices são enviados via **DMAC Ch1 → VIF1 → VU1** (`vu1_shader3d`), que transforma, ilumina e dispara `XGKICK` (PATH1) direto para o GS!
4. **Fim do frame (`next_frame`):** Descarrega o pacote GIF pendente, aguarda o VSync (`WaitVBlank`), troca os ponteiros de framebuffer (`DISPFB` ↔ `FRAME_1`) sem tearing e atualiza telemetria de uso de CPU (`cpu_usage()`).

---

## 4. Peculiaridades Críticas do Hardware Tratadas pelo SDK

### A. Cor e Alpha do Graphics Synthesizer (`0..=0x80` e `Modulate`)
- **Alpha:** O GS usa `0x80` (`128`) como 100% opaco. Qualquer valor acima de `0x80` é tratado como `1.0` ou clampado pelo SDK em `rgba(...)`.
- **Modulação de texturas (`TexFunction::Modulate`):** Quando uma textura ou glifo de fonte é desenhado com uma cor `Rgba32`, o GS calcula:
  $$C_{\text{final}} = \frac{C_{\text{texel}} \times C_{\text{vértice}}}{128}$$
  Logo, `C_vértice = 128` reproduz exatamente a cor da textura (`1.0×`), enquanto `255` quase dobra o brilho (`1.99×`)! Por isso, o RustedPS2 oferece `tint_rgb(r, g, b)`, `tint_hex(0xRRGGBB)` e `Color::NEUTRAL_TINT`.

### B. Proteção contra `DMAC BUSERR` e Limite de Payload do `ps2ips`
- O servidor IOP `ps2ips` clássico possui um buffer interno RPC de ~1 KB; chamadas `send`/`recv` maiores que ~900 bytes causam corrupção de pilha no IOP ou `DMAC BUSERR` no EE.
- O driver `ps2-io/src/net.rs` do RustedPS2 segmenta automaticamente transferências TCP/UDP em fatias seguras de até **896 bytes** com buffers alinhados a 16 bytes e flush explícito de D-Cache (`WritebackDcache`) antes do SIF RPC.

### C. Crash Handlers & Panic Screen em Pilha Isolada
- Durante o boot (`__rt::install_crash_handlers`), o runtime instala tratadores de exceção MIPS de baixo nível (nível 1 e nível 2) e DMAC `BUSERR` usando uma pilha estática dedicada (`PANIC_STACK`).
- Mesmo se a stack principal corromper ou estourar, a Panic Screen consegue renderizar o relatório completo direto na VRAM do GS via modo de emergência sem depender do estado corrompido do `Ps2App`.

### D. TLS 1.3 Sem Alocação Dinâmica e Sem `AtomicU32`
- A CPU MIPS R5900 do PS2 não possui instruções LL/SC (`max-atomic-width = 0`). Todo o runtime (`ps2-tls`, `ps2::debug`, `ps2::net`) usa seções críticas via `ps2_hal::critical::without_interrupts` no MIPS e mantém `TlsBuffers` (~36 KB) em memória estática fixa, evitando alocações de heap ou estouros de stack durante handshakes HTTPS modernos.

### E. Boot Logo Compactado (`PSMT4`)
- O splash screen de inicialização do SDK usa textura indexada de 4 bits (`PSMT4` com CLUT de 16 cores), ocupando ~16 KB no binário final, e é descartado da VRAM antes de entregar o controle à função `main()` do usuário.
