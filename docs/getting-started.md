# Primeiros Passos & Guia da CLI (`rps2`)

Este guia ensina como instalar o ambiente, criar seu primeiro projeto RustedPS2, configurar vídeo/boot logo, empacotar assets e rodar no **PCSX2** ou em um **PlayStation 2 real**.

---

## 1. Pré-requisitos

- **Rust Nightly** com o componente `rust-src` (necessário para compilar `core` para o target customizado `mipsel-sony-ps2-llvm`):
  ```powershell
  rustup toolchain install nightly
  rustup component add rust-src --toolchain nightly
  ```
- **PCSX2** (opcional, recomendado para testar e depurar rápido no PC com `rps2 run` / `rps2 dev`).

Instale a CLI `rps2` a partir do repositório:

```powershell
cargo install --path crates/ps2-cli --force
rps2 doctor
```

O comando `rps2 doctor` verifica automaticamente:
1. Presença de `rustc` nightly e `rust-src`.
2. Target spec `targets/mipsel-sony-ps2-llvm.json` e linker script do Emotion Engine.
3. Instalação do PCSX2 detectada no sistema (ou via variável de ambiente `PCSX2_EXE`).

---

## 2. Criando e Executando seu Primeiro Projeto

Crie um projeto novo escolhendo um dos 3 templates (`3d`, `2d` ou `app`):

```powershell
rps2 new meu-jogo -t 3d
cd meu-jogo
```

Estrutura gerada:

```text
meu-jogo/
├── Cargo.toml         # Dependência única: ps2
├── assets/            # Coloque PNG, WAV, TTF/OTF, OBJ/glTF aqui
├── irx/               # (Opcional) Coloque .irx de rede/USB/HDD para embed automático
├── rustedps2.ini      # (Opcional) Configura exibição/duração do boot logo
└── src/
    └── main.rs        # Ponto de entrada com #[ps2::main]
```

Para cozinhar automaticamente os arquivos de `assets/` em `target/cooked/data.rpak`, compilar o `.elf` MIPS e abrir no PCSX2 em um único comando:

```powershell
rps2 dev
```

Quer recompilar automaticamente sempre que salvar um arquivo `.rs` ou um asset? Use o modo watch:

```powershell
rps2 dev -w
```

---

## 3. Referência Completa da CLI `rps2`

Todos os comandos aceitam o caminho da pasta, um `Cargo.toml` ou o nome de um exemplo do workspace (ex.: `rps2 run ps2-browser`). Se omitido, usa o diretório atual.

### Comandos Principais
| Comando | Flags | O que faz |
|---|---|---|
| `rps2 new <dir>` | `-t\|--template 3d\|2d\|app` | Cria um projeto pronto com `Cargo.toml`, `src/main.rs` e pasta `assets/`. |
| `rps2 build [alvo]` | `-d\|--debug` | Cozinha `assets/` → `data.rpak`, compila o ELF MIPS (release por padrão) e roda o `ps2-elf-check`. |
| `rps2 run [alvo]` | `--pcsx2 <exe>`, `-d\|--debug` | Compila e inicia o ELF diretamente no PCSX2 com suporte a `host:`. |
| `rps2 dev [alvo]` | `-w\|--watch`, `--pcsx2 <exe>`, `-d\|--debug` | Ciclo completo de desenvolvimento (cozinhar + compilar + abrir no emulador, com auto-reload opcional). |
| `rps2 doctor` | — | Diagnostica toolchain Rust nightly, `rust-src`, target MIPS e PCSX2. |

### Assets, Empacotamento e Diagnóstico
| Comando | Flags | O que faz |
|---|---|---|
| `rps2 cook [arquivo\|dir] [out]` | `--psm psmt8\|psmt4\|psmct32`, `--loop`, `--size 20` | Converte automaticamente PNG/BMP → `.ps2tex`, OBJ/glTF → `.ps2mesh`, WAV → `.vag`, TTF/OTF → `.ps2font` (ou toda a pasta `assets/`). |
| `rps2 cook-tex <in> <out>` | `--psm psmt8\|psmt4\|psmct32` | Cozinha explicitamente uma textura para `.ps2tex` com paleta/swizzle GS. |
| `rps2 cook-mesh <in> <out>` | — | Cozinha modelo `.obj`/`.gltf` para `.ps2mesh`. |
| `rps2 cook-audio <in> <out>` | `--loop` | Converte `.wav` para Sony ADPCM `.vag` (SPU2). |
| `rps2 cook-font <in> <out>` | `--size 20` | Gera atlas de fonte UTF-8 `.ps2font` com suporte a acentuação PT-BR. |
| `rps2 pack <out.rpak> <arq...>` | — | Empacota múltiplos assets cozidos em um único arquivo `.rpak` alinhado. |
| `rps2 iso <boot.elf> [out.iso]` | `--vmode ntsc\|pal`, `--pack <arq>` (repetível) | Gera imagem ISO 9660 bootável com `SYSTEM.CNF` pronto para OPL, DVD ou PCSX2. |
| `rps2 inspect <arquivo>` | — | Mostra metadados detalhados de `.elf`, `.irx`, `.rpak`, `.ps2tex` ou `.ps2mesh`. |
| `rps2 check-elf <bin.elf>` | — | Valida se o ELF respeita arquitetura MIPS R5900, alinhamentos e limite de 32 MB de EE RAM. |
| `rps2 build-irx [mod]` | `--out <out.irx>`, `-d\|--debug` | Compila um driver IOP nativo em Rust (`iop/rps2-*`) para módulo `.irx` MIPS-I e valida relocações. |
| `rps2 check-irx <mod.irx>` | — | Valida cabeçalhos, tabela de imports/exports e segurança de um `.irx` IOP. |
| `rps2 proxy` | `--port 8080`, `--readability` | Inicia o Turbo Proxy local opcional para o `ps2-browser` (transcodificação de imagens e streaming). |
| `rps2 verify` | `--workspace`, `--example <nome>` | Executa validação unificada: `cargo clippy --workspace`, `cargo test --workspace` e build + `ps2-elf-check` de todos os exemplos MIPS. |

---

## 4. Configurando o Boot com `#[ps2::main(...)]`

O atributo `#[ps2::main]` elimina todo o boilerplate bare-metal (`ps2_main`, `#[panic_handler]`, `include_bytes!` alinhado do `data.rpak` e instalação dos Crash Handlers). Você pode personalizá-lo com parâmetros opcionais:

```rust
#[ps2::main(
    resolution = "640x448p", // ou "240p", "480i", "480p", "576p", "720p", "1080i", "vga", "svga", "xga"
    depth = 16,              // 32 (padrão) ou 16 (economiza ~1,7 MB de VRAM!)
    flicker_filter = false,  // true suaviza cintilação em modos entrelaçados (480i/512i)
    boot_logo = true,        // opcional: sobrescreve ou define padrão da splash screen RustedPS2
    audio = true             // opcional: embute e inicia `rps2-audio.irx` automaticamente para `ps2::sound::Synth`
)]
fn main() {
    // Seu código aqui!
}
```

### Valores aceitos em `resolution` (ou alias `res`)
- **NTSC:** `"256x224"`, `"320x224"`, `"320x240"` (`"240p"`), `"512x224"`, `"512x448"`, `"640x224"`, `"640x448"` (`"480i"` / `"ntsc"`), `"640x448p"` (`"480p"`), `"640x480p"`, `"720x480p"`
- **PAL:** `"320x256"`, `"512x512"`, `"640x256"`, `"640x512"` (`"pal"`), `"576p"` (`"640x576p"`)
- **HDTV:** `"720p"` (`640x360` escalado 2×2 para 1280×720), `"1080i_640"`, `"1080i"` (`960x540` escalado para 1920×1080i)
- **VESA / VGA:** `"vga"` (`640x480`), `"vga640_75"`, `"svga"` (`800x600`), `"xga"` (`1024x768`)

---

## 5. Controlando o Boot Logo com `rustedps2.ini`

No boot, o RustedPS2 pode exibir a splash screen animada do SDK (comprimida em `PSMT4` — apenas ~16 KB). Você pode ligar, desligar ou ajustar a duração sem recompilar o ELF criando um arquivo **`rustedps2.ini`** em um destes locais (em ordem de prioridade):

1. `host:rustedps2.ini` (na pasta do ELF ao rodar no PCSX2 ou PS2Link)
2. `mc0:/RUSTEDPS2/RUSTEDPS2.INI` (no Memory Card slot 1)
3. `cdrom0:\RUSTEDPS2.INI;1` (na raiz da ISO)
4. Empacotado dentro do `data.rpak` como `"rustedps2.ini"`

Exemplo de `rustedps2.ini`:

```ini
[boot]
# Aceita true/false, 1/0, yes/no, on/off, sim/nao
show_logo = true
# Duração entre 0.2 e 8.0 segundos (padrão: 2.4)
logo_duration = 1.8
```

> **Dica:** Para forçar o desligamento do logo direto no código (útil em ferramentas instantâneas ou testes), use `#[ps2::main(boot_logo = false)]`.

---

## 6. Embutimento Automático de Assets e Módulos IRX

- **`assets/` → `data.rpak`:** Sempre que `target/cooked/data.rpak` existir, `#[ps2::main]` embute automaticamente o pacote alinhado a 16 bytes e o registra no `Ps2App`. No código, basta chamar `load_image("hero.png")`, `load_font("font.ttf")`, `load_sound("jump.wav")` ou `load_model("ship.obj")` usando o caminho relativo original!
- **Módulos IRX (Rede / USB / HDD):** Coloque os `.irx` em `irx/` na raiz do projeto e use as macros em tempo de compilação (sem precisar escrever `build.rs`):
  - `embed_net_irx!()` → `ps2::net::NetIrxBundle<'static>` (`ps2dev9`, `netman`, `smap`, `ps2ip-nm`/`ps2ip`, `ps2ips`)
  - `embed_usb_irx!()` → `ps2::fs::UsbIrxBundle<'static>` (`usbd`, `usbhdfsd` ou stack BDM `bdm` + `bdmfs_fatfs` + `usbmass_bd`)
  - `embed_hdd_irx!()` → `ps2::fs::HddIrxBundle<'static>` (`iomanX`, `fileXio`, `ps2dev9`, `ps2atad`, `ps2hdd`, `ps2fs`, `cdfs`)

---

## 7. Panic Screen Integrada (Diagnóstico na TV/Monitor)

Se ocorrer um `panic!`, `unwrap()` em `None`/`Err`, acesso inválido de memória MIPS (`TLB`/`ADES`/`ADEL`) ou **`DMAC BUSERR`** em tempo de execução, o RustedPS2 captura a falha automaticamente em uma pilha isolada (`PANIC_STACK`), reinicializa o GS em modo seguro e exibe na tela:
- Origem e mensagem do erro (`file:line` ou código de exceção COP0 `Cause`/`EPC`/`BadVAddr`)
- Dump de registradores críticos e memória livre
- Opção de diagnóstico imediato sem travar em tela preta silenciosa.

Você também pode acionar a tela manualmente para depuração com `Debug::trigger_panic("origem", "detalhe")` (ver [Partículas, Vídeo, Debug & HW](api/particles-video-debug-hw.md)).

---

## Próximos Passos

- Entenda como os subsistemas conversam em **[Arquitetura & Hardware do PS2](architecture.md)**.
- Aprenda com código progressivo no **[Cookbook — Do Básico ao Avançado](examples-cookbook.md)**.
