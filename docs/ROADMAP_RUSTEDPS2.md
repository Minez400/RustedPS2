# RustedPS2 — Plano Mestre de Evolução (IRX, Organização, Internet, SDK e Bugs)

> **Documento vivo de arquitetura e execução do projeto RustedPS2.**
> Consolida todas as frentes estratégicas do SDK, toolchain, drivers IOP (`.irx`), motor gráfico/HTML, navegador moderno e garantia de qualidade no PlayStation 2 (EE R5900 294 MHz / 32 MB RAM / 4 MB GS VRAM + IOP R3000A 37 MHz / 2 MB RAM).

---

## 0. Estado Atual da Base (Baseline Verificada)

- **Workspace:** 17 crates (`ps2-formats`, `ps2-hal`, `ps2-dma`, `ps2-vu`, `ps2-gs`, `ps2-io`, `ps2-iop`, `ps2-irx`, `ps2-net`, `ps2-tls`, `ps2-engine`, `ps2-macros`, `ps2`, `ps2-elf-check`, `ps2-cooker`, `ps2-debug-bridge`, `ps2-cli`) + **7 drivers IOP nativos** (`iop/rps2-*`) + **13 exemplos MIPS** (`hello-ps2`, `cube-3d`, `engine-demo`, `dino-runner`, `pad-tester`, `file-manager`, `raytracer-room`, `ps2-browser`, `iop-tester`, `cube-clicker`, `cube-jumper`, `ps2-chat`, `ps2-media-player`).
- **Conquistas já entregues e validadas (`clippy` 0 avisos, `cargo test` 100%, 8/8 ELFs `ps2-elf-check PASS`):**
  - Tela de **Panic Screen** nativa no GS (`panic_screen.rs` + handlers de exceção EE + `DMAC BUSERR` ISR + `PANIC_STACK` isolada de 16 KB).
  - **Boot Logo P&B** ultraleve `PSMT4` (`9,5 KB`, `32 KB` VRAM) configurável via `rustedps2.ini`.
  - Correção do bug real `dmaGetAddr BUSERR` do `ps2ips.irx` (`PS2IPS_MAX_IO_CHUNK = 896`).
  - **HTTPS / TLS 1.3 nativo (`crates/ps2-tls`)** em Rust puro `#![no_std]` (`X25519` + `ChaCha20-Poly1305` + `AES-128-GCM` + `SHA-256` + X.509 SAN/CN), validado ao vivo em 6 sites modernos reais (`Wikipedia`, `Hacker News`, `CNN Lite`, `NPR`, `DuckDuckGo`, `Example.com`), com `gzip`, `final_url`, cache DNS LRU, Cookie Jar e imagens inline no `ps2-browser`.

```mermaid
flowchart LR
    B["Fase B: Organizacao e DRY"] --> A["Fase A: IRX Proprios em Rust"]
    B --> C["Fase C: Internet e Navegador Moderno"]
    A --> D["Fase D: Polimento do SDK e CLI"]
    C --> D
    D --> E["Fase E: Bugs, Hardening e Hardware Real"]
```

---

## FASE A — Ecossistema Próprio de IRX em Rust (`Thin IOP + Smart EE`)

**Objetivo:** Substituir gradualmente os drivers `.irx` legados em C do PS2SDK (lentos, acoplados ao IOP de 37 MHz/2 MB e com bugs conhecidos como o overflow do `ps2ips.irx`) por drivers próprios em Rust `#![no_std]`.

**Princípio Arquitetural (*Thin IOP + Smart EE*):**
- O **IOP (37 MHz, 2 MB RAM)** executa apenas drivers mínimos (3–15 KB cada) focados no acesso físico a registradores/IRQs + **ring-buffers SIF DMA em blocos grandes (16–64 KB)**.
- O **EE (294 MHz, 32 MB RAM — 8× mais rápido, 16× mais RAM)** executa toda a lógica complexa (TCP/IP, DHCP, FAT32/exFAT, APA/PFS, cache de setores) em Rust seguro, sem *buffer overflows* nem ponteiros crus de C.

### Marcos da Fase A

| Marco | Entregável | Status | Ganho Principal |
| :--- | :--- | :--- | :--- |
| **A.1** | **Toolchain IRX Nativo** (`mipsel-sony-ps2-iop.json`, `ps2_iop.ld`, `crates/ps2-iop`, `crates/ps2-irx`, `rps2 build-irx`/`check-irx`/`inspect`) + `iop/rps2-core` (`rps2-core.irx`, 2,5 KB) + cliente EE `ps2-io::iop_bridge` | ✅ **Concluído** | Compilação e verificação MIPS I 100% em Rust puro (`rustc` + `rust-lld`), zero GCC, burst 4 KB com FNV-1a |
| **A.2** | **Fundação DEV9/SPEED** (`iop/rps2-dev9` → `rps2-dev9.irx`, 3,0 KB, IRQ 13 mux + EEPROM 93C46 MAC + biblioteca residente `rps2dev9`) | ✅ **Concluído** | Base limpa em Rust puro para Ethernet SMAP e HDD ATA compartilhando o barramento SPEED |
| **A.3** | **Stack de Rede 100% Nossa** (`iop/rps2-smap` → `rps2-smap.irx` 8,5 KB + `crates/ps2-net` Ethernet/ARP/IPv4/ICMP/DHCP/UDP/TCP com janela 32 KB no EE + `embed_native_net_irx!`) | ✅ **Concluído** | Substitui 142 KB de IRXs de rede por 11,6 KB nossos; TCP/IP roda a 294 MHz no EE direto junto do `ps2-tls` |
| **A.4** | **Stack HDD 100% Nosso** (`iop/rps2-ata` ATA/UDMA em `0xB000_0040` + APA/PFS no EE) | ✅ **Concluído** | Driver ATA-6 nativo em Rust (`rps2-ata.irx`) com `IDENTIFY`, LBA28/LBA48 e diagnóstico ao vivo no `iop-tester` |
| **A.5** | **Stack USB 100% Nosso** (`iop/rps2-usb` controlador OHCI `0xBF80_1600` + Bulk/Control) | ✅ **Concluído** | Driver OHCI 1.0a em Rust (`rps2-usb.irx`) com controle/bulk e detecção de erros em todos os TDs |
| **A.6** | **Áudio Streaming Próprio** (`iop/rps2-audio` SPU2 AutoDMA + resampler 16.16) | ✅ **Concluído** | Ring-buffer 128 KB, `FN_SET_THRESHOLD`, resampler 8–48 kHz e integração direta com `SynthEngine` |

---

## FASE B — Organização, Modularidade e Arquitetura do Repositório

**Objetivo:** Manter a base enxuta, previsível, fácil de navegar e 100% aderente à regra **Zero Monolitos** (`<= 350–400` linhas por arquivo) e **DRY** conforme o projeto cresce.

### B.1 — Padronização de Workspace & Contrato de Qualidade
- ✅ Alinhado `exclude` em [Cargo.toml](../Cargo.toml) listando explicitamente todos os **11 exemplos** e **7 IRXs**.
- ✅ Criado [CONSTRAINTS.md](../CONSTRAINTS.md) na raiz fixando métricas verificáveis (0 avisos `clippy -D warnings`, 0 `f64` em `ps2-elf-check`, 0 dependências externas nos crates runtime `#![no_std]`, limite de linhas por módulo e orçamento EE/VRAM/SPU2/IOP).

### B.2 — Quebra de Arquivos Grandes (`> 400 linhas` identificados na auditoria)
Refatorar em submódulos coesos sem alterar APIs públicas:
1. ✅ [crates/ps2-hal/src/syscall.rs](../crates/ps2-hal/src/syscall.rs) → separado em `syscall.rs`, `syscall_asm.rs` e `syscall_intr.rs`.
2. [crates/ps2-engine/src/html.rs](../crates/ps2-engine/src/html.rs) → separar tipos/DOM (`html_doc.rs`) e parser de tags (`html_parse.rs`).
3. [crates/ps2-engine/src/image_jpeg.rs](../crates/ps2-engine/src/image_jpeg.rs) → separar IDCT/Huffman (`image_jpeg_core.rs`) do decodificador de scans (`SOF0`/`SOF1`/`SOF2`).
4. ✅ [crates/ps2-io/src/http.rs](../crates/ps2-io/src/http.rs) → separado em `http_url.rs` (parser + resolução relativa) e `http.rs` (codec HTTP/1.1 + chunked).
5. [crates/ps2-engine/src/panic_screen.rs](../crates/ps2-engine/src/panic_screen.rs) → separar renderer GS de emergência (`panic_gs.rs`) da formatação de registradores (`panic_fmt.rs`).
6. [crates/ps2-io/src/sif_cmd_hw.rs](../crates/ps2-io/src/sif_cmd_hw.rs) e [crates/ps2-engine/src/texture.rs](../crates/ps2-engine/src/texture.rs) → extrair helpers de upload e cache.
7. ✅ [examples/ps2-chat/src/main.rs](../examples/ps2-chat/src/main.rs) (923 linhas) → dividido em `main.rs`, `app.rs`, `osk.rs` e `ui.rs`; [examples/cube-jumper](../examples/cube-jumper/src/main.rs) → modularizado em `levels/` e `models/`.
8. Demais arquivos grandes (`sig_verify.rs`, `deflate.rs`, `world_renderer_pass.rs`, `ps2/src/draw.rs`, `mc_slot.rs`, `cube-clicker/game.rs`, `ps2-browser/ui.rs`) → divisão progressiva conforme forem tocados.

### B.3 — Consolidação DRY de Utilitários Compartilhados
- Extrair utilitários hoje duplicados entre `examples/ps2-browser`, `examples/file-manager` e `ps2-engine` para `crates/ps2-engine/src/str_util.rs` e `crates/ps2-engine/src/ui_widgets.rs`:
  - `FixedStackWriter`, `copy_utf8_prefix`, `clip_prefix_utf8`, `clip_suffix_utf8`.
  - `draw_pill`, barras de rolagem (`draw_scrollbar`), caixas de diálogo/modal e parser `.ini` reutilizável (hoje `boot_ini.rs` só lê `rustedps2.ini`; generalizar para servir também `browser.ini` e configs de jogos!).

### B.4 — Documentação Técnica Viva
- ✅ Atualizados [docs/README.md](README.md), [docs/architecture.md](architecture.md), [docs/api/README.md](api/README.md) (16 módulos detalhados, incluindo [docs/api/iop-and-irx.md](api/iop-and-irx.md)) e [docs/examples-cookbook.md](examples-cookbook.md).

---

## FASE C — Internet & Navegador Web Moderno (`ps2-browser`)

| Subfase | Escopo | Status |
| :--- | :--- | :--- |
| **C.1 — HTTPS / TLS 1.3 + HTTP/1.1 Moderno** | `crates/ps2-tls` (X25519, ChaCha20-Poly1305, AES-128-GCM, SHA-256, X.509 SAN/CN), `gzip`, `final_url`, DNS Cache LRU, Cookie Jar, 1 MB buffer | ✅ **Concluída** |
| **C.2 — Imagens Modernas & VRAM `PSMCT16`** | JPEG Progressivo (`SOF2`) + IDCT downscale (>1024 px até 4K), PNG Adam7 + 1/2/4/16-bit, GIF89a (LZW), ICO, texturas `PSMCT16` com dithering Bayer 4×4 + GS `TEXA` (**dobro de imagens na VRAM: 4 → 8**) | ✅ **Concluída** |
| **C.3 — HTML5 Semântico, CSS-Lite, Formulários & Modo Leitura** | UTF-8 PT-BR preservado, entidades numéricas `&#...;`, `display:none`/`hidden`, cores/alinhamento, tabelas/`<blockquote>`/`<ol>`, `<form>`/`<input>` GET/POST (busca nativa), filtro de trackers `1×1`, `data-src` lazy-img, `<meta refresh>`, Modo Leitura | ✅ **Concluída** |
| **C.4 — UX Console de Nova Geração** | Carregamento **progressivo de imagens (1/frame)**, fonte anti-aliased `.ps2font` (`browser_ui.ps2font`, 11 KB) com **minúsculas + PT-BR**, teclado/mouse USB (`input_ext.rs`), OSK com `SHIFT` + símbolos, controle de Imagens ON/OFF e persistência `browser.ini` (`config.rs`) | ✅ **Concluída** |
| **C.5 — Modo Turbo Opcional (`rps2 proxy`)** | Subcomando opcional `rps2 proxy [--port 8080] [--readability]` no PC para transcodificar WebP/AVIF/PNG → JPEG enxuto e limpar `<script>`/`<style>`/`<svg>` (desligado por padrão; PS2 segue 100% standalone) | ✅ **Concluída** |

---

## FASE D — Polimento do SDK (`crates/ps2`, `ps2-engine`, `ps2-cli`, `ps2-cooker`)

**Objetivo:** Tornar o RustedPS2 tão ergonômico, seguro e previsível quanto uma engine moderna, escondendo armadilhas sutis do hardware do PS2 por trás de APIs claras.

### D.1 — Ergonomia da Fachada `ps2::prelude` & Cores GS
- **Resolver de vez a armadilha de brilho 2× do GS `Modulate`:**
  - Hoje `SpriteParams::at(x, y)` inicia com `tint: Rgba32::WHITE` (`255, 255, 255`), que em `TexFunction::Modulate` multiplica a textura por `255/128 = 1.99×` (superexpondo fotos e sprites se o dev esquecer de passar `.tint(tint_rgb(255, 255, 255))`!).
  - **Solução limpa:** padronizar `Rgba32::NEUTRAL_TINT` (`128, 128, 128, 0x80`) como default de `SpriteParams::at` (com método explícito `.overbright_tint(...)` para quem quiser brilho >1×) e documentar/oferecer `text_srgb!` ou conversão automática coerente no `UiContext` para que `rgb(94, 110, 134)` renda a cor sRGB esperada sem ficar lavado!
- Re-exportar `try_create_rgba_texture`, `try_update_rgba_texture`, `try_create_rgb5551_texture` e `try_update_rgb5551_texture` diretamente em `ps2::prelude`.
- Adicionar `System::uptime_ms()` / `System::uptime_secs()` e parser `IniFile` genérico em `ps2::config`.

### D.2 — CLI `rps2` de Primeira Classe (`crates/ps2-cli`)
- `rps2 build --all-examples`: compila e roda `ps2-elf-check` em todos os 8 exemplos com tabela resumida de tamanho `.elf`, RAM ocupada, instruções e status `PASS/FAIL`.
- ✅ `rps2 verify [--workspace] [--example <nome>]`: comando único de CI local (`clippy -D warnings` + `cargo test --workspace` + build/check de todos os 11 exemplos com `--target-dir` compartilhado).
- `rps2 irx build <dir>`: pipeline completo de compilação MIPS-I + `elf2irx` (Fase A.1).
- `rps2 doctor`: validar também target IOP, ferramentas `llvm-objdump`/`llvm-readelf` e presença de IRXs.
- `rps2 new`: incluir suporte opcional ao `rustedps2.ini` (boot logo on/off) e Panic Screen já configurados no template.

### D.3 — Motor Gráfico, Tipografia e Áudio (`ps2-engine` & `ps2-cooker`)
- Incluir uma **fonte proporcional open-source compacta** cozida no `ps2-cooker` (com minúsculas + PT-BR) pronta para qualquer app usar via `FontHandle` sem precisar criar `.ttf` do zero.
- Melhorar `audio_stream.rs` para streaming contínuo de WAV/ADPCM em double-buffer sem cliques.
- Adicionar opção de filtro **Bilinear (`MMAG=Linear`)** opcional em `SpriteParams` (hoje `Tex1_1 = 0x01` força `Nearest` sempre — útil para pixel art, mas fotos e UI escalada ficam muito mais bonitas com Bilinear opcional!).

---

## FASE E — Correções de Bugs, Hardening e Validação em Hardware Real

**Objetivo:** Caçar bugs latentes, endurecer segurança e criptografia, e garantir estabilidade rocha-sólida tanto no PCSX2 quanto em consoles PlayStation 2 reais (Fat e Slim).

### E.1 — Backlog Técnico de Bugs e Hardening Prioritários
1. **Superexposição 2× em `SpriteParams` / texto `Modulate`:** auditar todos os 8 exemplos após padronizar `SpriteParams` default tint para `128,128,128` e garantir cores sRGB exatas.
2. **Hardening do `crates/ps2-tls`:**
   - Adicionar verificação opcional de assinatura **`CertificateVerify`** (`Ed25519` e `ECDSA P-256 SHA-256`) e validação de janela de validade X.509 (`notBefore`/`notAfter`) usando o RTC real do PS2 (`ps2_io::rtc`).
   - Suportar `TLS_AES_256_GCM_SHA384` (ou fallback claro) para servidores que desativem SHA-256.
   - Zerar chaves efêmeras (`client_sk`, `shared_secret`, `handshake_secret`) na memória com `write_volatile` após o handshake (*zeroize* zero-dependências).
   - Adicionar teste unitário explícito de `HelloRetryRequest` (`HRR`) + `KeyUpdate` bidirecional em `rfc_vectors.rs`.
3. **Resiliência de Rede (`ps2::net` / `ps2-io`):**
   - Limite de tempo total por requisição (`deadline` global) para evitar travamento se um servidor enviar 1 byte por segundo (*slowloris* / rede instável).
   - Tratar `Content-Encoding: deflate` além de `gzip` e respostas `304 Not Modified` / `204 No Content` sem tentar parsear corpo vazio.
   - Verificar envio `POST` com `Content-Type: application/x-www-form-urlencoded` (necessário para formulários da Fase C.3).
4. **Higiene de Exemplos Fora do Workspace:**
   - Rodar `cargo clippy` também sobre os 8 exemplos (via `rps2 verify`), garantindo 0 avisos mesmo nos crates excluídos do workspace raiz.
5. **Coerência de Cache & Alinhamento em Hardware Real (EE R5900):**
   - Auditar todo buffer passado a DMA (`GIF`, `VIF1`, `SIF`, `SPR`) garantindo alinhamento `16 B` (DMA) / `64 B` (cache line EE para buffers lidos após DMA IOP→EE!) e `FlushCache(0)` antes de leituras/escritas.
   - Validar os cenários críticos da **Panic Screen** em PCSX2 (exceção `AdEL`, `panic!()`, `DMAC BUSERR`) e confirmar exibição legível mesmo após modo 3D com Z-Buffer ativo.

### E.2 — Matriz de Validação Obrigatória (Definition of Done por Marco)
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` → **0 avisos**
- [ ] `cargo test --workspace` → **100% aprovado**
- [ ] `rps2 build` + `ps2-elf-check` nos **8 exemplos MIPS** → **0 avisos + `PASS (R5900 hardware safe)`**
- [ ] Orçamento de RAM (`ps2-browser <= 16 MB / 32 MB`, demais exemplos `<= 8 MB`) e GS VRAM verificados
- [ ] Teste funcional no **PCSX2** (DEV9 Sockets, `host:`, controles DualShock 2, boot logo e sites reais HTTP/HTTPS)

---

## Ordem Prática Recomendada de Execução

1. **Curto Prazo (Vitória Rápida + Base Limpa):**
   - **Fase B.1 + B.3** (`Cargo.toml`, `CONSTRAINTS.md`, utilitários DRY) + **Fase E.1 #1** (corrigir default tint 2× em `SpriteParams`) + **Fase D.2** (`rps2 verify`).
2. **Médio Prazo — Frente Navegador (C.2 → C.3 → C.4):**
   - **C.2** (JPEG `SOF2` progressivo + `PSMCT16` 8 imagens + PNG Adam7/GIF/ICO) → transforma imediatamente Wikipedia e sites com fotos!
   - **C.3** (HTML5 + CSS-Lite `display:none` + formulários GET/POST + Modo Leitura) + **C.4** (fonte proporcional com minúsculas + imagens progressivas 1/frame + USB kbd/mouse).
3. **Médio/Longo Prazo — Frente IRX Próprios em Rust (A.1 → A.2 → A.3 → A.4 → A.5):**
   - **A.1 + A.2** (Toolchain `elf2irx` + `ps2-iop` + `rps2-ips.irx` rodando no PCSX2) → prova o toolchain e acelera o navegador 4× sem `BUSERR`.
   - **A.3** (Rede 100% nossa: `rps2-dev9` + `rps2-smap` + TCP/IP no EE) → elimina lwIP no IOP.
   - **A.4 + A.5** (HDD `rps2-atad` + USB OHCI `rps2-usbd` + FAT32/exFAT/PFS no EE) → independência total do PS2SDK!
4. **Fechamento & Hardening (E.1 #2–#5 + C.5 `rps2 proxy` opcional):**
   - Criptografia `CertificateVerify` + *zeroize*, auditoria de hardware real Fat/Slim e proxy opcional para sites 100% SPA/JS.
