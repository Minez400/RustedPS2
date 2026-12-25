# Getting Started & `rps2` CLI Guide

This guide walks through setting up the toolchain, creating your first RustedPS2 project, configuring video/boot logo settings, packing assets, and running on **PCSX2** or real **PlayStation 2** hardware.

---

## 1. Prerequisites

- **Rust Nightly** with the `rust-src` component (needed to build `core` for the custom `mipsel-sony-ps2-llvm` target):
  ```powershell
  rustup toolchain install nightly
  rustup component add rust-src --toolchain nightly
  ```
- **PCSX2** (optional, recommended for fast PC testing with `rps2 run` / `rps2 dev`).

Install the `rps2` CLI from source (or download prebuilt binaries from GitHub Releases):

```powershell
cargo install --path crates/ps2-cli --force
rps2 doctor
```

`rps2 doctor` automatically verifies:
1. `rustc` nightly and `rust-src`.
2. Target spec `toolchains/targets/mipsel-sony-ps2-llvm.json` and the Emotion Engine linker script.
3. PCSX2 installation (or `PCSX2_EXE` environment variable).

---

## 2. Creating & Running Your First Project

Create a new project using one of the 3 templates (`3d`, `2d`, or `app`):

```powershell
rps2 new my-game -t 3d
cd my-game
```

Generated layout:

```text
my-game/
├── Cargo.toml         # Single dependency: ps2
├── assets/            # Drop PNG, WAV, TTF/OTF, OBJ/glTF files here
├── irx/               # (Optional) Place network/USB/HDD .irx modules for auto-embedding
├── rustedps2.ini      # (Optional) Configure boot logo visibility & duration
└── src/
    └── main.rs        # Entry point using #[ps2::main]
```

Cook `assets/` into `target/cooked/data.rpak`, compile the MIPS `.elf`, and launch it in PCSX2 in a single command:

```powershell
rps2 dev
```

Enable watch mode to rebuild automatically whenever you save a `.rs` file or asset:

```powershell
rps2 dev -w
```

---

## 3. Complete `rps2` CLI Reference

All commands accept a directory path, a `Cargo.toml` path, or a workspace example name (e.g. `rps2 run ps2-browser`). When omitted, the current directory is used.

### Core Commands
| Command | Flags | Description |
|---|---|---|
| `rps2 new <dir>` | `-t\|--template 3d\|2d\|app` | Scaffolds a ready-to-build project with `Cargo.toml`, `src/main.rs`, `rustedps2.ini`, and `assets/`. |
| `rps2 build [target]` | `-d\|--debug` | Cooks `assets/` → `data.rpak`, builds the MIPS ELF (release by default), and runs `ps2-elf-check`. |
| `rps2 run [target]` | `--pcsx2 <exe>`, `-d\|--debug` | Builds and launches the ELF directly in PCSX2 with `host:` mounted. |
| `rps2 dev [target]` | `-w\|--watch`, `--pcsx2 <exe>`, `-d\|--debug` | Full dev loop (cook + build + launch in emulator, with optional auto-reload). |
| `rps2 doctor` | — | Checks Rust nightly, `rust-src`, MIPS target spec, and PCSX2. |

### Assets, Packaging & Diagnostics
| Command | Flags | Description |
|---|---|---|
| `rps2 cook [file\|dir] [out]` | `--psm psmt8\|psmt4\|psmct32`, `--loop`, `--size 20` | Automatically converts PNG/BMP → `.ps2tex`, OBJ/glTF → `.ps2mesh`, WAV → `.vag`, TTF/OTF → `.ps2font` (or an entire `assets/` folder). |
| `rps2 cook-tex <in> <out>` | `--psm psmt8\|psmt4\|psmct32` | Explicitly cooks a texture to `.ps2tex` with GS palette/swizzle. |
| `rps2 cook-mesh <in> <out>` | — | Cooks `.obj`/`.gltf` models into `.ps2mesh`. |
| `rps2 cook-audio <in> <out>` | `--loop` | Converts `.wav` into Sony ADPCM `.vag` (SPU2). |
| `rps2 cook-font <in> <out>` | `--size 20` | Generates a UTF-8 `.ps2font` atlas with Latin/accented glyph support. |
| `rps2 cook-video <in> -o <out>` | `--codec mjpeg\|mpeg2`, `--size WxH`, `--fps N` | Transcodes `.mp4`/`.mkv`/`.avi` via `ffmpeg` into `.ps2vid` with synced PCM audio. |
| `rps2 pack <out.rpak> <files...>` | — | Packs multiple cooked assets into a single 16-byte-aligned `.rpak` archive. |
| `rps2 iso <boot.elf> [out.iso]` | `--vmode ntsc\|pal`, `--pack <file>` (repeatable) | Generates a bootable ISO 9660 image with `SYSTEM.CNF` ready for OPL, DVD, or PCSX2. |
| `rps2 inspect <file>` | — | Displays metadata for `.elf`, `.irx`, `.rpak`, `.ps2tex`, or `.ps2mesh`. |
| `rps2 check-elf <bin.elf>` | — | Verifies MIPS R5900 safety, zero `f64` symbols, alignments, and the 32 MB EE RAM limit. |
| `rps2 build-irx [mod]` | `--out <out.irx>`, `-d\|--debug` | Compiles a native Rust IOP driver (`iop/rps2-*`) into a MIPS-I `.irx` module and validates relocations. |
| `rps2 check-irx <mod.irx>` | — | Validates IOP `.irx` headers, import/export tables, and relocation safety. |
| `rps2 proxy` | `--port 8080`, `--readability` | Starts the optional local Turbo Proxy for `ps2-browser` (image transcoding and streaming). |
| `rps2 verify` | `--workspace`, `--example <name>` | Runs unified validation: `cargo clippy --workspace`, `cargo test --workspace`, and build + `ps2-elf-check` for all 13 MIPS examples. |

---

## 4. Configuring Boot with `#[ps2::main(...)]`

`#[ps2::main]` eliminates bare-metal boilerplate (`ps2_main`, `#[panic_handler]`, aligned `include_bytes!` for `data.rpak`, and Crash Handler installation). Customize it with optional parameters:

```rust
#[ps2::main(
    resolution = "640x448p", // or "240p", "480i", "480p", "576p", "720p", "1080i", "vga", "svga", "xga"
    depth = 16,              // 32 (default) or 16 (saves ~1.7 MB VRAM!)
    flicker_filter = false,  // true reduces flicker on interlaced modes (480i/512i)
    boot_logo = true,        // optional: toggles or overrides the RustedPS2 splash screen
    audio = true             // optional: embeds and starts `rps2-audio.irx` for `Synth` / `Music`
)]
fn main() {
    // Your code here!
}
```

### Supported `resolution` values (or alias `res`)
- **NTSC:** `"256x224"`, `"320x224"`, `"320x240"` (`"240p"`), `"512x224"`, `"512x448"`, `"640x224"`, `"640x448"` (`"480i"` / `"ntsc"`), `"640x448p"` (`"480p"`), `"640x480p"`, `"720x480p"`
- **PAL:** `"320x256"`, `"512x512"`, `"640x256"`, `"640x512"` (`"pal"`), `"576p"` (`"640x576p"`)
- **HDTV:** `"720p"` (`640x360` scaled 2×2 to 1280×720), `"1080i_640"`, `"1080i"` (`960x540` scaled to 1920×1080i)
- **VESA / VGA:** `"vga"` (`640x480`), `"vga640_75"`, `"svga"` (`800x600`), `"xga"` (`1024x768`)

---

## 5. Controlling the Boot Logo with `rustedps2.ini`

At startup, RustedPS2 can display the animated SDK splash screen (compressed in `PSMT4` — ~16 KB). Toggle or tune its duration without recompiling by placing **`rustedps2.ini`** in one of these locations (in priority order):

1. `host:rustedps2.ini` (next to the ELF in PCSX2 or PS2Link)
2. `mc0:/RUSTEDPS2/RUSTEDPS2.INI` (Memory Card slot 1)
3. `cdrom0:\RUSTEDPS2.INI;1` (ISO root)
4. Packed inside `data.rpak` as `"rustedps2.ini"`

Example `rustedps2.ini`:

```ini
[boot]
# Accepts true/false, 1/0, yes/no, on/off
show_logo = true
# Duration between 0.2 and 8.0 seconds (default: 2.4)
logo_duration = 1.8
```

> **Tip:** Force-disable the boot logo directly in code with `#[ps2::main(boot_logo = false)]`.

---

## 6. Automatic Asset & IRX Embedding

- **`assets/` → `data.rpak`:** Whenever `target/cooked/data.rpak` exists, `#[ps2::main]` automatically embeds the 16-byte-aligned archive and registers it with `Ps2App`. Call `load_image("hero.png")`, `load_font("font.ttf")`, `load_sound("jump.wav")`, or `load_model("ship.obj")` using the original relative path.
- **IRX modules (Network / USB / HDD):** Place `.irx` files in `irx/` (or rely on the bundled SDK drivers) and invoke the compile-time macros (no `build.rs` needed):
  - `embed_net_irx!()` → `ps2::net::NetIrxBundle<'static>` (`ps2dev9`, `netman`, `smap`, `ps2ip-nm`/`ps2ip`, `ps2ips`)
  - `embed_usb_irx!()` → `ps2::fs::UsbIrxBundle<'static>` (`usbd`, `usbhdfsd` or BDM stack `bdm` + `bdmfs_fatfs` + `usbmass_bd`)
  - `embed_hdd_irx!()` → `ps2::fs::HddIrxBundle<'static>` (`iomanX`, `fileXio`, `ps2dev9`, `ps2atad`, `ps2hdd`, `ps2fs`, `cdfs`)

---

## 7. Built-in Panic Screen (On-Screen Diagnostics)

If a runtime `panic!`, failed `unwrap()`, invalid MIPS memory access (`TLB`/`ADES`/`ADEL`), or **`DMAC BUSERR`** occurs, RustedPS2 catches it on an isolated stack (`PANIC_STACK`), resets the GS into a safe display mode, and renders:
- Error source and message (`file:line` or COP0 exception registers `Cause`/`EPC`/`BadVAddr`)
- Critical register dump and free memory readout
- Immediate visual diagnostics instead of a silent black screen.

You can also trigger it manually while testing with `Debug::trigger_panic("source", "detail")` (see [Particles, Video, Debug & HW](api/particles-video-debug-hw.md)).

---

## Next Steps

- Learn how subsystems interact in **[Architecture & PS2 Hardware](architecture.md)**.
- Explore progressive examples in the **[Cookbook — Basics to Advanced](examples-cookbook.md)**.
