# IOP Drivers & Native IRX Modules (`ps2-iop` & `ps2-irx`)

`Toolchain / IOP Crates` (`crates/ps2-iop`, `crates/ps2-irx`, `iop/*`) · CLI: `rps2 build-irx`, `rps2 check-irx`, `rps2 inspect`

100% **pure-Rust (`#![no_std]`)** SDK for compiling, packing, and verifying **`.irx` (MIPS-I R3000A)** modules that execute on the PlayStation 2 **IOP** co-processor — with zero GCC or external PS2SDK build dependency.

---

## When to Use

- Write or maintain hardware drivers on the IOP (SMAP Ethernet, DEV9, ATA/HDD, OHCI USB, SPU2 Audio, EE↔IOP bridge) following the **Thin IOP + Smart EE** model.
- Pack a MIPS-I ELF32 (`rust-lld --emit-relocs`) into a relocatable `.irx` accepted by the PS2 BIOS module loader.
- Validate MIPS-I instruction legality, `R_MIPS_HI16`/`R_MIPS_LO16` relocation pairing, and dynamic relocation before running on hardware or PCSX2.

---

## Example

### Build and verify the 7 native drivers via `rps2`

```powershell
# Compile all drivers under iop/ into toolchains/irx/native/*.irx
rps2 build-irx

# Verify MIPS-I legality, IOPMOD header, and relocations
rps2 check-irx toolchains/irx/native/rps2-audio.irx

# Inspect sections, symbols, and binary size
rps2 inspect toolchains/irx/native/rps2-smap.irx
```

### Minimal Rust IOP module (`ps2-iop`)

```rust
#![no_std]
#![no_main]

use ps2_iop::{ModuleStatus, version_bcd};

#[no_mangle]
pub extern "C" fn _start(_argc: i32, _argv: *const *const u8) -> i32 {
    let _ver = version_bcd(1, 0); // 0x0100
    // Register export table / SIFRPC handler / IOP IRQ here...
    ModuleStatus::Resident.as_raw()
}
```

---

## API Reference

### Included Native Drivers (`iop/` → `toolchains/irx/native/`)

| Driver | Binary `.irx` | Responsibility |
|---|---|---|
| `iop/rps2-core` | `rps2-core.irx` | High-throughput EE↔IOP bridge (4 KB bursts with FNV-1a integrity). |
| `iop/rps2-dev9` | `rps2-dev9.irx` | SPEED/DEV9 foundation: IRQ 13 mux, 93C46 EEPROM (MAC), and resident `rps2dev9` library. |
| `iop/rps2-smap` | `rps2-smap.irx` | SMAP Ethernet driver (RX/TX raw frames directly to EE `ps2-net` TCP/IP stack). |
| `iop/rps2-ata` | `rps2-ata.irx` | ATA-6/UDMA driver (`0xB000_0040`) with `IDENTIFY` and LBA28/LBA48 read/write. |
| `iop/rps2-usb` | `rps2-usb.irx` | OHCI 1.0a USB controller (`0xBF80_1600`) with Control/Bulk transfers. |
| `iop/rps2-audio` | `rps2-audio.irx` | SPU2 AutoDMA streaming, 64 KB ring buffer, and 16.16 resampler (`#[ps2::main(audio = true)]`). |
| `iop/rps2-ips` | `rps2-ips.irx` | Lightweight EE↔IOP socket bridge. |

### IOP Runtime (`crates/ps2-iop`)

| Module / Type | Description | Quick Example |
|---|---|---|
| `ModuleStatus` | `_start` return code: `Resident` (`0`), `NoResident` (`1`), `RemovableResident` (`2`). | `ModuleStatus::Resident.as_raw()` |
| `version_bcd(maj, min) -> u16` | Encodes `(major, minor)` as 16-bit BCD (`(1, 2) -> 0x0102`). | `version_bcd(1, 0)` |
| `ps2_iop::abi` | IRX import/export table headers (`IrxImportTable`, `IrxExportTable`) and IOP syscall stubs. | `use ps2_iop::abi::*;` |
| `ps2_iop::kernel` | IOP kernel wrappers (`intrman`, `thbase`, `thsemap`, `sifman`, `sifcmd`, `loadcore`). | `use ps2_iop::kernel::*;` |
| `ps2_iop::hw` | Safe MMIO helpers for IOP registers (`SPEED`, `SPU2`, `OHCI`, `DMAC`). | `use ps2_iop::hw::*;` |
| `ps2_iop::ring` | Bounds-checked, DMA-aligned EE↔IOP ring buffers. | `use ps2_iop::ring::*;` |
| `ps2_iop::sync` | Synchronization primitives and IRQ-masked critical sections on the IOP. | `use ps2_iop::sync::*;` |
| `smap_proto` / `ata_proto` / `usb_proto` | Binary wire protocols shared between EE (`ps2-io`/`ps2-net`) and IOP (`iop/*`). | `use ps2_iop::smap_proto::*;` |

### IRX Packer & Verifier (`crates/ps2-irx`)

| Item | Description | Quick Example |
|---|---|---|
| `pack_elf_to_irx(elf, &cfg)` | Converts a MIPS-I ELF32 (`--emit-relocs`) into a valid `.irx` with `.iopmod`. | `pack_elf_to_irx(&elf, &IrxPackConfig::default())?` |
| `verify_irx_bytes(irx)` | Checks MIPS-I instructions, `HI16`/`LO16` relocations, and simulates dynamic relocation. | `let rep = verify_irx_bytes(&bytes)?;` |
| `IopModHeader` / `IrxPackStats` / `IrxVerifyReport` | Module metadata, pack stats, and verification report. | `println!("{:?}", rep);` |

---

> **See also:** [Architecture & Hardware](../architecture.md) · [System, Files & Archives](system-fs-archive.md) · [Networking & TLS 1.3](network-and-tls.md) · [API Index](README.md)
