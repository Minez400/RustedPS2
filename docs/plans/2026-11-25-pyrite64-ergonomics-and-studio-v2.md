# Plano Mestre v2: Sintaxe Ultra-Simples (`ps2`), Pyrite64 Ergonomics, Arquitetura PS2, Pipeline de Assets & Studio v2

> **For agentic workers:** REQUIRED SUB-SKILL: Use `superpowers:subagent-driven-development` (recommended) or `superpowers:executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deixar programar para **PlayStation 2 em Rust** tão simples quanto **Macroquad / Raylib / Pyrite64** — com `1` única dependência (`ps2`) no `Cargo.toml`, loop direto `#[ps2::main] fn main() { while next_frame() { ... } }`, carregamento em 1 linha de **imagens (NPOT/sprites)**, **fontes `.ttf/.otf` (com acentuação PT-BR)**, **modelos 3D `.glb` via VU1** e **áudio `.wav` SPU2**, funções diretas para **RAM livre (`free_ram_kb()`, `free_vram_kb()`)**, **FPS (`fps()`)**, **resolução (`set_resolution(Res::...)`)** e **RustedPS2 Studio v2** com layout Pyrite64 + fix do PCSX2.

**Architecture:** Camadas limpas sem monolitos (`<= 300` linhas/arquivo) e zero `alloc` nos hot paths:
1. **Trilha A — Telemetria, Resoluções & Camada Fácil (`ps2-hal`, `ps2-gs`, `ps2-engine`, `ps2-macros`, `ps2` facade)**
   - **3 níveis de ergonomia sobre o mesmo motor seguro (`EngineCell` single-owner em `#![no_std]`):**
     - **Nível 1 (Loop Direto):** `#[ps2::main] fn main()` + `while next_frame()` (sem precisar declarar `struct`, `impl trait`, `AppConfig`, `mod assets` ou passar `&mut ps2` em todo lugar!).
     - **Nível 2 (Cenas & Scripts estilo Pyrite64):** `#[ps2::script]` + `load_scene("level_02")` conectando campos editáveis no Inspector do Studio.
     - **Nível 3 (Baixo Nível):** acesso direto a `ps2::raw::{Ps2App, VramAllocator, GifPacket, Vu1ProgramManager}` quando precisar de controle fino.
2. **Trilha B — Pipeline Completo de Assets Estilo Pyrite64 (`ps2-formats`, `ps2-cooker`, `ps2-vu`, `ps2-io`, `ps2-cli`)**
3. **Trilha C — RustedPS2 Studio v2 & Descoberta Automática de PCSX2 (`ps2-cli`, `studio-core`, `studio-app`)**

**Tech Stack:** Rust `#![no_std]` (`mipsel-sony-ps2-llvm`), `ps2` (facade única), `ps2-macros` (`proc_macro` zero-deps sem `syn`/`quote`), `ps2-engine`, `ps2-hal`, `ps2-gs`, `ps2-dma`, `ps2-vu`, `ps2-io`, `ps2-formats`, `ps2-cooker` (`image 0.25`, `gltf 1.4`, `hound 3.5`, `fontdue 0.9.5` [verificado crates.io]), `ps2-cli`, `studio-core`, `studio-app` (`eframe 0.32`, `egui 0.32`, `egui_dock 0.17`, `egui-snarl 0.8`, `rfd 0.17.0` [verificado crates.io]).

**Global Constraints:**
- Zero `alloc` nos hot paths do runtime PS2; macro `text!(...)` formata em buffer de stack (`StackWriter<256>`).
- Zero `static_mut_refs` ou UB: acesso ao singleton em `EngineCell` protegido por flag reentrante em `#![no_std]`.
- Zero placeholders, mocks falsos ou warnings (`cargo clippy --workspace --all-targets -- -D warnings` + `cargo test --workspace` + verificação de ELF MIPS em cada tarefa).

**Review Focus:**
- Simplicidade máxima da sintaxe de usuário (`1` dep `ps2`, zero `mod assets`, zero `.expect()` obrigatório em demos/jogos rápidos, cores e teclas direto no `prelude`).
- Fidelidade aos símbolos reais de `toolchains/linkscripts/ps2_ee.ld` e limites físicos do PS2 (EE/GS 4MB/VU1/IOP/SPU2).
- Descoberta automática + `Browse PCSX2...` eliminando `[RUN ERR] PCSX2 executable not found`.

---

## 1. Comparação de Sintaxe: Como Era vs Como Vai Ficar

### Antes (`engine-demo/src/main.rs` atual — 507 linhas + 7 dependências no `Cargo.toml`)
Exigia `#![feature(asm_experimental_arch)]`, `static mut FONT_SWIZZLED`, `VramAllocator`, `GsDoubleBuffer`, `GifPacket<1024>`, `DmaChainBuilder`, `encode_xyoffset`, `encode_xyz2`, `ScreenVert`, leitura manual do `Timer0`, `#[panic_handler]` manual e `extern "C" fn ps2_main() -> !`.

### Depois — Nível 1: Modo Direto (Estilo Macroquad / Raylib — ~25 linhas!)

`Cargo.toml` do jogo do usuário (apenas **1 dependência**):
```toml
[package]
name = "meu-jogo-ps2"
version = "0.1.0"
edition = "2021"

[dependencies]
ps2 = { path = ".../crates/runtime/ps2" }
```

`src/main.rs`:
```rust
#![no_std]
#![no_main]
use ps2::prelude::*;

#[ps2::main]
fn main() {
    let nave = load_image("nave.png");     // PNG de qualquer tamanho (NPOT seguro!)
    let font = load_font("pixel.ttf");     // TTF/OTF cozido com acentos PT-BR!
    let sfx  = load_sound("pulo.wav");     // WAV -> VAG ADPCM na SPU2!
    let cube = spawn_cube([0.0, 0.0, 0.0], 1.15);
    let mut x = 80.0;

    while next_frame() {
        x += pad(0).stick_x() * 180.0 * dt();
        rotate(cube, 0.4 * dt(), 0.9 * dt(), 0.0);

        if pad(0).just_pressed(Btn::Cross) { play_sound(sfx); }
        if pad(0).just_pressed(Btn::Select) { set_resolution(Res::NTSC_320x224); }
        if pad(0).just_pressed(Btn::Start)  { set_resolution(Res::NTSC_640x448); }

        draw_scene();
        draw_image(nave, x, 300.0);
        text!(font, 24, 36, WHITE, "Olá PlayStation 2!");
        text!(24, 412, CYAN, "{} | {:.1} FPS | RAM: {} KB | VRAM: {} KB",
              resolution_name(), fps(), free_ram_kb(), free_vram_kb());
        show_debug();
    }
}
```

### Nível 2: Modo Cenas & Scripts (Estilo Pyrite64 para Jogos Maiores)

```rust
#[ps2::script]
pub struct Player {
    pub speed: f32, // Exposto no Inspector do RustedPS2 Studio (igual P64_DATA)
    sfx: Sound,
}

impl Player {
    fn on_start(&mut self, _obj: Obj) {
        self.sfx = load_sound("pulo.wav");
    }

    fn on_update(&mut self, obj: Obj, dt: f32) {
        obj.move_by(pad(0).stick_x() * self.speed * dt, 0.0, 0.0);
        if pad(0).just_pressed(Btn::Cross) { play_sound(self.sfx); }
        if obj.hits("Portal") { load_scene("boss_room"); }
    }
}
```

### Catálogo Completo da API Simples (`ps2::prelude::*`)

| Categoria | Funções / Macros Simples | O que Faz por Baixo dos Panos |
|---|---|---|
| **Entrada & Loop** | `#[ps2::main]`, `next_frame()`, `dt()` | Inicializa GS/DMAC/Timers/Pad/Audio, monta `.rpak` auto-cozido por `build.rs`, mede `dt`, faz double-buffer + VSync no fim do frame e emite `#[panic_handler]` + `ps2_main` em MIPS. |
| **RAM Livre** | `free_ram_kb()`, `free_ram_mb()`, `free_ram_bytes()`, `free_vram_kb()`, `free_spu2_kb()`, `memory_stats()` | Lê símbolos de `toolchains/linkscripts/ps2_ee.ld` (`__bss_end`, `__heap_start`, `__stack_top`, `__stack_base`, `__spad_*`) + `$sp` (`$29`) real, `VramAllocator::usage()` (4 MB) e `spu2` (2 MB). |
| **FPS & CPU** | `fps()`, `frame_time_ms()`, `cpu_usage()`, `show_debug()`, `debug_line!(...)` | EE `Timer0` (`576 kHz`, tratamento de wrap 16-bit + EMA) e barra HUD Pyrite64 em 1 palavra. |
| **Resolução & Cor** | `set_resolution(Res::...)`, `set_16bit_color(bool)`, `resolution_name()`, `screen_size()` | Presets verificados `ps2sdk` (`NTSC_320x224`, `NTSC_512x448`, `NTSC_640x448`, `NTSC_480P`, `PAL_640x512`), `wait_vsync()`, realocação VRAM segura e recarga automática de fonte/UI. |
| **Imagens & Sprites** | `load_image("a.png")`, `draw_image(tex, x, y)`, `draw_sprite(...)`, `draw_nine_slice(...)` | Padding NPOT automático, `PSMT4`/`PSMT8` swizzled + CLUT, cache Pinned/LRU nos 4 MB VRAM e UV fixo sem sangramento. Fallback visual checkerboard se faltar arquivo (zero crash). |
| **Fontes & Texto** | `load_font("f.ttf")`, `text!(x, y, "...")`, `text!(font, x, y, COR, "...")`, `text_shadow!(...)`, `measure_text(...)` | Cooker `.ttf`/`.otf` → `.ps2font` (`fontdue 0.9.5`) com gutter `1px` + acentuação PT-BR + formatação stack `StackWriter<256>` (zero heap!). Fonte `5x7` built-in sempre pronta sem carregar nada. |
| **3D, Cena & Áudio** | `spawn_cube(...)`, `load_model("m.glb")`, `load_scene("s")`, `draw_scene()`, `set_camera(...)`, `load_sound("s.wav")`, `play_sound(s)` | Chunks `<= 72` verts em microprograma **VU1 PATH1**, `SceneManager` limpando VRAM transitória e SPU2 ADPCM `.vag` dentro dos 2 MB. |
| **Controle & Save** | `pad(0).down(Btn::...)`, `just_pressed(...)`, `stick_x()`, `stick_y()`, `rumble(...)`, `save_slot(...)`, `load_slot(...)` | SIF assíncrono não-bloqueante para DualShock 2 e Memory Card `mc0:` com checksum. |

---

## 2. Pesquisa Técnica: Pyrite64 & Arquitetura Real do PlayStation 2

### 2.1 Como o Pyrite64 Funciona (e o que Trazemos para o RustedPS2)
- **Pipeline Automático no Build (`src/build/`):** o usuário só salva `.png`, `.ttf`, `.glb`, `.wav` em `assets/`. Ao clicar **`▶ Run`**, `projectBuilder` / `sceneBuilder` / `scriptBuilder` cozinham apenas os arquivos alterados, geram metadados das cenas + `P64_DATA` dos scripts e executam direto no emulador.
- **Gestão Global de Assets & Cenas (`P64::SceneManager` + `P64::AssetManager`):** UI/HUD ficam residentes enquanto texturas e modelos da fase anterior são liberados de forma determinística na troca de cena.
- **Node Graph Compilado:** eventos visuais viram código nativo compilado junto do projeto.
- **Editor 5-Zonas:** Menu bar limpa (`File/Project/Scene/Build/Emulator`), toolbar com **`▶ Run`** sem caixas de caminho sobrando, `Scenes` + `SceneGraph`, Viewport 3D (`W/E/R`), `Inspector` contextual (Entidade + **Preview visual de Asset**), `Assets`, `Project Settings`, `ROM/Memory Inspector` e `Log` (`Clear/Copy/Save` removendo ANSI).

### 2.2 Arquitetura Real do Hardware PlayStation 2 (e Contas Reais de Memória)
- **EE R5900 (`294.9 MHz`, `32 MB RAM` + `16 KB Scratchpad`):** apenas `f32` em hardware (`f64` é rejeitado pelo `ps2-elf-check`); cache write-back exige alinhamento DMA 16B / flush antes de envios gráficos.
- **GS (`147.4 MHz`, `4 MB eDRAM VRAM`):** largura de banda altíssima, porém **4 MB totais** para front/back/Z-buffer + texturas + CLUTs:
  - `640x448` **32-bit (`PSMCT32` + `PSMZ24`)**: buffers ocupam `3360 KB` → sobram só **`~736 KB`** para imagens e fontes!
  - `640x448` **16-bit (`PSMCT16S` + `PSMZ16S`)**: buffers caem pela metade (`1680 KB`) → sobram **`~2416 KB` (3.3x mais VRAM livre!)**.
  - `320x224 NI` **16-bit**: buffers ocupam `420 KB` → sobram **`~3676 KB` (~3.6 MB livres!)**.
  - Texturas exigem dimensões **potência de 2** (`<= 1024x1024`), formato indexado (`PSMT4`/`PSMT8`) + **Swizzle** (cache L1 GS de 8 KB), alfa **`0..=0x80`** (128 = 100%) e gutter `1px` nos atlas de fonte/sprite para evitar vazamento UV `10.4`.
- **VU1 + VIF1 (`PATH1`):** `16 KB` micro + `16 KB` data em double-buffer calcula MVP + iluminação em paralelo com a EE. `PATH3` atende 2D/UI/textos.
- **IOP + SPU2 (`2 MB Audio RAM` + DVD `2048 B/setor`):** controle DualShock 2, DVD, Memory Card e SPU2 ADPCM `.vag` operam por **SIF DMA assíncrono** sem travar o frame loop.

---

## 3. Roteiro de Implementação (11 Tarefas TDD em 3 Trilhas)

### Trilha A — Telemetria, Resoluções & Camada Ergonomica (`ps2-hal`, `ps2-gs`, `ps2-engine`, `ps2-macros`, `ps2`)

#### Task 1: `ps2-hal::mem` (EE RAM + `$sp`) e `ps2-hal::timer::FpsCounter`
- **Files:** Create `crates/runtime/ps2-hal/src/mem.rs`, Modify `timer.rs` e `lib.rs`.
- **Details:** `EeMemoryLayout` lendo `__bss_end`, `__heap_start`, `__stack_top`, `__stack_base`, `__spad_start`, `__spad_end` de `toolchains/linkscripts/ps2_ee.ld` + `$29` (`$sp`) via `asm!` em `cfg(target_arch = "mips")` (`from_raw_bounds` para host tests); `FpsCounter` no `Timer0` (`576_000 Hz`) com `wrapping_sub` 16-bit e EMA (`alpha = 0.1`).
- **TDD:** testar NTSC `9600` ticks (60 FPS), wrap `65_000 -> 9_064`, PAL `11_520` ticks (50 FPS) e bounds da memória EE → `cargo test -p ps2-hal` + `clippy -D warnings` → commit.

#### Task 2: Presets de Resolução (`ps2sdk`), `Bit16/Bit32` e Reconfiguração Segura da VRAM
- **Files:** Modify `crates/runtime/ps2-hal/src/gs_priv.rs`, `crates/runtime/ps2-gs/src/vram.rs` e `render.rs`.
- **Details:** `Resolution` (`Ntsc320x224`, `Ntsc512x448`, `Ntsc640x448`, `Ntsc640x448Progressive` `0x50`, `Pal640x512` `0x03`), `FramebufferDepth` (`Bit32`, `Bit16`), `VramAllocator::reconfigure_display` (sem sobrescrever texturas válidas; invalida e sinaliza recarga automática se crescer) e `GsDoubleBuffer::reconfigure` após `wait_vsync()`.
- **TDD:** testar timings CRTC e realocação `Bit32 <-> Bit16` e `320x224 <-> 640x448` → `cargo test -p ps2-hal -p ps2-gs` + `clippy` → commit.

#### Task 3: Núcleo `ps2-engine` (`StackWriter`, `MemoryStats`, `SceneManager`, `Ps2App`, `DebugOverlay`)
- **Files:** Modify `crates/runtime/ps2-io/src/spu2.rs` (`SPU2_RAM_BYTES` = 2 MB + `free_ram_bytes()`), Create `crates/runtime/ps2-engine/src/{fmt_stack.rs, telemetry.rs, scene.rs, world_renderer.rs, app.rs}` (`<= 300` linhas/arquivo).
- **Details:** `EngineCell` seguro (sem `static_mut_refs`), `MemoryStats`, `SceneManager`, `Ps2App`, `DebugOverlay`.
- **TDD:** testar `StackWriter<N>`, `MemoryStats` e ciclo `SceneManager` no host → `cargo test -p ps2-io -p ps2-engine` + `clippy` → commit.

#### Task 4: Facade `ps2` + Proc-Macros Zero-Deps `ps2-macros` (`#[ps2::main]`, `#[ps2::script]`, `text!`, Loop `while next_frame()`)
- **Files:**
  - Create `crates/runtime/ps2-macros/{Cargo.toml, src/lib.rs}` (proc-macro pure-Rust usando apenas `proc_macro` da stdlib — zero `syn`/`quote` — gerando `#[ps2::main]` com auto-mount opcional de `OUT_DIR/rustedps2_rpak.rs` + `ps2_main` + `#[panic_handler]` condicional apenas em `target_arch = "mips"`, e `#[ps2::script]` gerando metadados editáveis no Inspector).
  - Create `crates/runtime/ps2/{Cargo.toml, src/lib.rs, src/prelude.rs}` (1 única crate para o usuário importar! Reexporta `load_image`, `draw_image`, `load_font`, `text!`, `text_shadow!`, `load_sound`, `play_sound`, `load_model`, `load_scene`, `spawn_cube`, `rotate`, `draw_scene`, `next_frame`, `dt`, `fps`, `free_ram_kb`, `free_vram_kb`, `free_spu2_kb`, `set_resolution`, `Res::*`, `pad`, `Btn::*`, `show_debug`, cores `WHITE`, `CYAN`, `RED`, etc., além de `pub mod raw` com o acesso completo ao hardware!).
  - Modify root `Cargo.toml` members.
- **TDD:** testar expansão das macros e chamadas `ps2::prelude::*` em ambiente host headless (`while next_frame()` simulado + `text!` em `StackWriter`) → `cargo test -p ps2` + `clippy` → commit.

---

### Trilha B — Pipeline Completo de Assets Estilo Pyrite64 (Imagens, Fontes `.ttf`, Auto-Cook, VU1 & Áudio)

#### Task 5: Imagens NPOT-Safe & Sprites 2D/9-Slice com Cache Pinned/LRU na VRAM
- **Files:** Modify `crates/shared/ps2-formats/src/header.rs` (`content_width`/`content_height` em `reserved`), `crates/tools/ps2-cooker/src/texture.rs` (padding automático NPOT até `1024x1024` + modo `Auto` `PSMT4/PSMT8/32`), Create `crates/runtime/ps2-engine/src/{texture.rs, sprite.rs}` (`TextureHandle`, fallback checkerboard para arquivo ausente, cache Pinned vs LRU e `draw_sprite` / `draw_nine_slice`).
- **TDD:** testar PNG `100x60` cozido para `128x64` preservando UVs úteis + reuso de handle no cache sem duplicar VRAM → commit.

#### Task 6: Fontes Customizadas `.ttf` / `.otf` → `.ps2font` (PT-BR Unicode + Anti-Bleeding `1px`)
- **Files:** Create `crates/shared/ps2-formats/src/font.rs` (mágico `P2FN`), Modify `crates/shared/ps2-formats/src/{lib.rs, rpak.rs}` (`AssetKind::Font`), Modify `crates/tools/ps2-cooker/Cargo.toml` (`fontdue = "0.9.5"` [verificado]), Create `crates/tools/ps2-cooker/src/font.rs` (rasterizador gerando atlas `PSMT4`/`PSMT8` com `1px` gutter e ASCII + PT-BR `áéíóúâêôãõçÁÉÍÓÚÂÊÔÃÕÇ`), Modify `crates/tools/ps2-cli/src/cook_cmd.rs` (`cook-font`) e `crates/runtime/ps2-engine/src/font.rs` (mantém `5x7` built-in + `FontHandle`, `draw_text`, `draw_text_shadow`, `measure_text`, alinhamento).
- **TDD:** testar round-trip `.ps2font`, presença de glifos PT-BR, gutter `>= 1px` e `measure_text` → commit.

#### Task 7: Auto-Cook Incremental (`assets/` → `data.rpak` + `rustedps2_rpak.rs`) & VFS Unificado
- **Files:** Create `crates/tools/ps2-cooker/src/pipeline.rs` (`cook_project_assets` incremental com cache mtime/size gerando `data.rpak` 2048B + constantes `assets::*` + blob para auto-mount em `#[ps2::main]`), Modify `crates/tools/ps2-cli/src/builder.rs`, Modify `crates/runtime/ps2-io/src/vfs.rs` + Create `crates/runtime/ps2-engine/src/asset_loader.rs` (`Embedded` / `Host` / `Cdrom` alinhado em 2048 B).
- **TDD:** testar 2 execuções em pasta `assets/` temporária provando cache hit na 2ª passada e lookup FNV-1a dos assets no `.rpak` → commit.

#### Task 8: VU1 `PATH1` Renderer, Áudio SPU2, DualShock 2 Completo, `MemoryCard` e Migração do `engine-demo` + `rps2 new`
- **Files:** Modify `crates/runtime/ps2-io/src/pad.rs` (`left_stick`, `right_stick`, `just_pressed`, `set_rumble`), Create `crates/runtime/ps2-io/src/mc.rs` (`SaveSlot` com checksum), Modify `crates/runtime/ps2-vu/src/vu1.rs` + Create `basic_3d.rs` (microprograma VU1 `PATH1` para `.ps2mesh`), Modify `crates/runtime/examples/engine-demo/{Cargo.toml, build.rs, src/main.rs}` (reduzindo de 507 linhas para ~35–50 linhas usando `ps2::prelude::*`, carregando imagem, fonte/overlay, FPS, RAM livre e troca de resolução no controle!) e `crates/tools/ps2-cli/src/scaffold.rs` (templates `game-3d`, `game-2d`, `homebrew-app` com 1 dep `ps2` e sintaxe ultra-limpa!).
- **TDD & Verificação MIPS:** `cargo test --workspace; cargo clippy --workspace --all-targets -- -D warnings; cargo run -p ps2-cli -- build crates/runtime/examples/engine-demo/Cargo.toml --release` (ELF aprovado no `ps2-elf-check`) → commit.

---

### Trilha C — RustedPS2 Studio v2 (Visual Pyrite64 + Previews + Fix do PCSX2)

#### Task 9: Correção Definitiva de `PCSX2 executable not found` (`ps2-cli` + `studio-app`)
- **Files:** Modify `crates/tools/ps2-cli/src/doctor.rs` (escanear pastas padrão Windows `%ProgramFiles%\PCSX2`, `%LOCALAPPDATA%\Programs\PCSX2`, `%USERPROFILE%\Downloads\PCSX2*`, `%USERPROFILE%\Desktop\PCSX2*`, `C:\Emulators\PCSX2`, etc.), Modify `crates/studio/studio-app/Cargo.toml` (`rfd = "0.17.0"` [verificado]), Create `crates/studio/studio-app/src/config.rs` (persistir caminho do PCSX2 e projetos recentes), Modify `crates/studio/studio-app/src/app.rs` (botão **`Browse PCSX2...`**).
- **TDD:** testar auto-discovery em árvore Windows simulada e persistência de config → commit.

#### Task 10: Menu Bar Pyrite64 (`File/Project/Scene/Build/Emulator`), Toolbar Limpa (`Save`, `Build`, `▶ Run`) & Modal `New Project...`
- **Files:** Create `crates/studio/studio-app/src/menu_toolbar.rs`, Modify `crates/studio/studio-app/src/app.rs`.
- **Details:** `▶ Run` executa auto-cook incremental → build ELF MIPS → abre PCSX2; inputs de novo projeto vão para modal `File -> New Project...`.
- **TDD:** testar validação de caminho/template do modal e ações de menu → commit.

#### Task 11: Dock 5-Zonas Estilo Pyrite64, Gizmos `W/E/R`, `Assets` + Preview Visual de Imagem/Fonte, `Project Settings`, `Memory & ISO Inspector`, `NodeGraph` Codegen e `Log`
- **Files:**
  - Modify `crates/studio/studio-core/src/{project.rs, nodegraph.rs}` (`ProjectSettings`, `ScriptProp`, `nodegraph` gerando código Rust real compatível com `ps2::prelude::*`).
  - Create `crates/studio/studio-core/src/memory_budget.rs` (32 MB EE RAM + 4 MB VRAM + 2 MB SPU2 RAM + setores DVD ISO / `.rpak` + `strip_ansi_codes`).
  - Create `crates/studio/studio-app/src/panels/{mod.rs, scenes.rs, scene_graph.rs, inspector.rs, assets.rs, memory_iso.rs, project_settings.rs, log_console.rs}` (`<= 300` linhas/arquivo — com **preview visual real** no Inspector para `.png`/`.ps2tex` e atlas `.ttf`/`.ps2font`, `Copy Log`/`Save Log` sem ANSI, botões `Cook` e `Add to Scene`).
  - Refactor `crates/studio/studio-app/src/viewport.rs` + Create `viewport/gizmo.rs` (`[W] Move`, `[E] Rotate` anéis RGB, `[R] Scale` + overlay com FPS alvo e VRAM estimada).
- **Validação Final:** `cargo test --workspace; cargo clippy --workspace --all-targets -- -D warnings; cargo build --release -p studio-app` + smoke launch da GUI + rebuild `engine-demo` ELF/ISO → commit.
