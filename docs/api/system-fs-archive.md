# ⚙️ Sistema, Arquivos & Archives (`ps2::system`, `ps2::fs`, `ps2::archive`)

`📥 Importável` (`use ps2::system::*;` · `use ps2::fs::*;` · `use ps2::archive::*;`) · Atalhos no prelude: `free_ram_kb`, `free_ram_mb`, `memory_stats`

Subsistemas operacionais do PlayStation 2: diagnóstico de hardware (RAM, CPU R5900, ROMVER, relógio RTC), carregamento de drivers `.irx`, threads cooperativas do EE, sistema de arquivos unificado (`host:`, `cdrom0:`, `mc0:`, `mass:`, `hdd0:`/`pfs0:`) e leitura de pacotes `.rpak`/`.tar`/`.zip` com descompressão GZIP/Zlib/Deflate.

---

## 💡 Quando Usar

- Consultar RAM livre, versão/região do BIOS, data/hora do relógio interno (RTC) ou sair de volta ao OSDSYS.
- Carregar módulos `.irx` no IOP ou lançar outro `.elf` (`LoadExecPS2`).
- Ler/escrever arquivos em `host:`, CD/DVD (`cdrom0:`), pendrive USB (`mass:`) ou HD interno (`hdd0:`/`pfs0:`).
- Descompactar assets sob demanda de `.rpak`, `.tar`, `.zip` ou streams `gzip`/`zlib` sem alocador de heap.

---

## 🎯 Exemplo de Uso

```rust
use ps2::system::System;
use ps2::fs::{Fs, MountPoint, OpenFlags, VfsReadSeek};
use ps2::archive::Archive;

// Diagnóstico do console
let ram_mb = System::ram_mb(); // 32 (retail) ou 128 (TOOL)
let now = System::clock();     // Option<Ps2DateTime>

// Formatação segura para ISO 9660 (`cdrom0:\ASSETS\LEVEL1.RPAK;1`)
let mut path_buf = [0u8; 64];
let path = Fs::format_path(MountPoint::Cdrom0, "assets/level1.rpak", &mut path_buf);

// Abre arquivo RAII e monta Archive .rpak
if let Ok(file) = Fs::open(path, OpenFlags::RDONLY) {
    if let Ok(mut pak) = Archive::mount_rpak(file) {
        let mut scratch = [0u8; 4096];
        let mut out = [0u8; 8192];
        let _n = pak.read_auto("map.bin", &mut scratch, &mut out);
    }
}
```

---

## 📖 Referência da API

### Sistema, Relógio, IRX & Boot (`ps2::system::System`)

| Método | Retorno | Descrição |
|---|---|---|
| `System::ram_bytes()` / `System::ram_mb()` | `usize` | EE RAM total detectada (`32 MB` retail / `128 MB` DevKit TOOL). |
| `System::free_ram_kb()` | `usize` | EE RAM livre atual em KB (`free_ram_kb()` / `free_ram_mb()` no prelude). |
| `System::cpu_info()` / `System::cpu_ticks()` | `EeCpuInfo` / `u32` | Revisão COP0 PRId do R5900 e contador `COP0 Count` (~294,912 MHz). |
| `System::romver()` | `Result<RomVersion, SifError>` | Versão e região do BIOS (`rom0:ROMVER`: NTSC-U, PAL, NTSC-J). |
| `System::clock()` | `Option<Ps2DateTime>` | Relógio RTC com bateria (`year, month, day, hour, minute, second`). |
| `System::load_irx(path, args)` | `Result<i32, SifError>` | Carrega driver `.irx` no IOP de um caminho (`host:`, `mc0:`, `cdrom0:`). |
| `System::load_irx_buffer(bytes, args)` | `Result<i32, SifError>` | Carrega `.irx` diretamente de `&[u8]` embutido no ELF. |
| `System::reboot_iop(img_path)` | `Result<(), SifError>` | Reinicia o IOP (`None` = reset limpo; `Some(path)` = IOPRP/UDNL). |
| `System::load_elf(path)` | `!` | Executa outro `.elf` via `LoadExecPS2` (ex.: `"mc0:/BOOT/BOOT.ELF"`). |
| `System::exit_to_browser()` / `System::exit(code)` | `!` | Retorna limpo ao OSDSYS (menu do PS2) ou ao loader com código. |

### Threads EE, Semáforos & Timers (`ps2::system`)

| Tipo / Função | Descrição | Exemplo Rápido |
|---|---|---|
| `Timer` (`HwTimer`) | Timers de hardware `Timer1` e `Timer2` (nunca toca no `Timer3` do BIOS). | `ps2::hw::timer::scope_us(\|\| { ... })` |
| `ThreadHandle` / `ThreadStack` | Multithreading cooperativo nativo no Emotion Engine. | `System::thread_id()`, `System::yield_thread(p)` |
| `Semaphore` / `Ps2Mutex<T>` | Primitivas de sincronização entre threads EE. | `System::sleep_thread()` |

### Sistema de Arquivos (`ps2::fs`)

| Prefixo | Dispositivo | Montagem / Requisito |
|---|---|---|
| `host:` | Pasta local do PC (PCSX2 / PS2Link) | Nativo via `FILEIO` (zero IRX extra). |
| `cdrom0:` | CD/DVD ou ISO (`cdrom0:\DATA.RPAK;1`) | Nativo ou `Fs::mount_cdfs_with`. |
| `mc0:` / `mc1:` | Memory Card slots 1 e 2 | Nativo ou direto via [Memory Card](memory-card.md). |
| `mass:` / `mass0:` | Pendrive / HD USB FAT32/exFAT | `Fs::mount_mass_with(&embed_usb_irx!())`. |
| `hdd0:` / `pfs0:` | HD Interno APA/PFS do PS2 Fat | `Fs::mount_hdd_with(&embed_hdd_irx!())` + `Fs::mount_pfs0("hdd0:+PART")`. |

| Função / Tipo `ps2::fs` | Descrição | Exemplo Rápido |
|---|---|---|
| `Fs::format_path(mount, rel, &mut buf)` | Formata separadores e sufixo `;1` do ISO 9660 automaticamente. | `Fs::format_path(MountPoint::Cdrom0, "a.bin", &mut b)` |
| `Fs::open(path, flags) -> Result<FileHandle, VfsError>` | Abre arquivo RAII (implementa `VfsReadSeek`; fecha no `Drop`). | `Fs::open("host:data.bin", OpenFlags::RDONLY)?` |
| `Fs::stat` / `Fs::mkdir` / `Fs::remove` / `Fs::rmdir` | Consulta metadados (`IoStat`) e manipula arquivos/diretórios. | `let st = Fs::stat("host:cfg.bin")?;` |
| `fio_dopen` / `fio_dread` / `fio_dclose` | Listagem de diretórios `FILEIO` (`fxio_*` / `FxioFileHandle` para HDD). | `let fd = fio_dopen("mass:/");` |
| `RpakStreamIndex` / `AsyncLoader` | Streaming por setor de `.rpak` grandes e carregamento cooperativo sem travar 60 FPS. | `RpakStreamIndex::open(...)` |

### Arquivos Empacotados & Compressão (`ps2::archive`)

| Função / Tipo | Descrição | Exemplo Rápido |
|---|---|---|
| `Archive::mount_rpak(reader)` / `mount_tar(reader)` / `mount_zip(reader, size)` | Monta `.rpak`, `.tar` ou `.zip` (Store/Deflate) sobre qualquer `VfsReadSeek`. | `let mut z = Archive::mount_zip(f, len)?;` |
| `archive.read_auto(path, &mut scratch, &mut out)` | Lê e descomprime entrada pelo caminho relativo. | `z.read_auto("lvl/map.bin", &mut tmp, &mut out)?` |
| `TarReader::open` / `ZipStoreReader::open` | Acesso direto por índice (`.find(path)`). | `tar.find("readme.txt")` |
| `inflate_gzip` / `inflate_zlib` / `inflate_raw` | Descompressão RFC 1951/1952/1950 pura em Rust `#![no_std]`. | `inflate_gzip(&src, &mut dst)?` |

---

> 🔗 **Veja também:** [Memory Card & Saves](memory-card.md) · [Rede & TLS](network-and-tls.md) · [Partículas, Vídeo & HW](particles-video-debug-hw.md) · [Índice da API](README.md)
