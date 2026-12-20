# 🧩 Drivers IOP & Módulos IRX Nativos (`ps2-iop` & `ps2-irx`)

`📥 Crates de Toolchain/IOP` (`crates/ps2-iop`, `crates/ps2-irx`, `iop/*`) · CLI: `rps2 build-irx`, `rps2 check-irx`, `rps2 inspect`

SDK 100% em **Rust puro (`#![no_std]`)** para compilar, empacotar e verificar módulos **`.irx` (MIPS I R3000A)** que rodam no coprocessador **IOP** do PlayStation 2 — sem depender de GCC nem de binários externos do PS2SDK.

---

## 💡 Quando Usar

- Escrever ou manter drivers de hardware no IOP (Ethernet SMAP, DEV9, ATA/HDD, USB OHCI, Áudio SPU2, ponte EE↔IOP) seguindo o modelo **Thin IOP + Smart EE**.
- Empacotar um ELF32 MIPS I (`rust-lld --emit-relocs`) em `.irx` relocável aceito pelo loader nativo do BIOS do PS2.
- Validar legalidade de instruções MIPS I, pareamento de relocations `R_MIPS_HI16`/`R_MIPS_LO16` e relocação dinâmica antes de rodar no console/PCSX2.

---

## 🎯 Exemplo de Uso

### Compilar e verificar os 7 drivers nativos via CLI `rps2`

```powershell
# Compila todos os drivers em iop/ para toolchains/irx/native/*.irx
rps2 build-irx

# Verifica legalidade MIPS I, cabeçalho IOPMOD e relocations
rps2 check-irx toolchains/irx/native/rps2-audio.irx

# Inspeciona seções, símbolos e tamanho do binário IRX
rps2 inspect toolchains/irx/native/rps2-smap.irx
```

### Estrutura mínima de um módulo IOP em Rust (`ps2-iop`)

```rust
#![no_std]
#![no_main]

use ps2_iop::{ModuleStatus, version_bcd};

#[no_mangle]
pub extern "C" fn _start(_argc: i32, _argv: *const *const u8) -> i32 {
    let _ver = version_bcd(1, 0); // 0x0100
    // Registra tabela de exports / handler SIFRPC / IRQ no IOP...
    ModuleStatus::Resident.as_raw()
}
```

---

## 📖 Referência da API

### Drivers Nativos Incluídos (`iop/` → `toolchains/irx/native/`)

| Driver | Binário `.irx` | Responsabilidade |
|---|---|---|
| `iop/rps2-core` | `rps2-core.irx` | Ponte EE↔IOP de alta vazão (bursts 4 KB com integridade FNV-1a). |
| `iop/rps2-dev9` | `rps2-dev9.irx` | Fundação SPEED/DEV9: mux de IRQ 13, EEPROM 93C46 (MAC) e biblioteca residente `rps2dev9`. |
| `iop/rps2-smap` | `rps2-smap.irx` | Driver Ethernet SMAP (RX/TX frames Ethernet direto para a pilha TCP/IP `ps2-net` no EE). |
| `iop/rps2-ata` | `rps2-ata.irx` | Driver ATA-6/UDMA (`0xB000_0040`) com `IDENTIFY` e leitura/escrita LBA28/LBA48. |
| `iop/rps2-usb` | `rps2-usb.irx` | Controlador USB OHCI 1.0a (`0xBF80_1600`) com transferências Control/Bulk. |
| `iop/rps2-audio` | `rps2-audio.irx` | Streaming SPU2 AutoDMA, ring-buffer 128 KB e resampler 16.16 (usado por `#[ps2::main(audio = true)]`). |
| `iop/rps2-ips` | `rps2-ips.irx` | Ponte de sockets leve compatível com fluxo EE↔IOP. |

### Runtime IOP (`crates/ps2-iop`)

| Módulo / Tipo | Descrição | Exemplo Rápido |
|---|---|---|
| `ModuleStatus` | Código de retorno de `_start`: `Resident` (`0`), `NoResident` (`1`), `RemovableResident` (`2`). | `ModuleStatus::Resident.as_raw()` |
| `version_bcd(maj, min) -> u16` | Codifica `(major, minor)` em BCD 16-bit (`(1, 2) -> 0x0102`). | `version_bcd(1, 0)` |
| `ps2_iop::abi` | Cabeçalhos de import/export IRX (`IrxImportTable`, `IrxExportTable`) e stubs de syscall IOP. | `use ps2_iop::abi::*;` |
| `ps2_iop::kernel` | Wrappers de kernel IOP (`intrman`, `thbase`, `thsemap`, `sifman`, `sifcmd`, `loadcore`). | `use ps2_iop::kernel::*;` |
| `ps2_iop::hw` | Acesso MMIO seguro para registradores do IOP (`SPEED`, `SPU2`, `OHCI`, `DMAC`). | `use ps2_iop::hw::*;` |
| `ps2_iop::ring` | Ring buffers EE↔IOP com checagem de limites e alinhamento DMA. | `use ps2_iop::ring::*;` |
| `ps2_iop::sync` | Primitivas de sincronização e seções críticas com suspensão de IRQ no IOP. | `use ps2_iop::sync::*;` |
| `smap_proto` / `ata_proto` / `usb_proto` | Contratos binários compartilhados entre EE (`ps2-io`/`ps2-net`) e IOP (`iop/*`). | `use ps2_iop::smap_proto::*;` |

### Empacotador & Verificador IRX (`crates/ps2-irx`)

| Item | Descrição | Exemplo Rápido |
|---|---|---|
| `pack_elf_to_irx(elf, &cfg)` | Converte ELF32 MIPS I (`--emit-relocs`) em `.irx` válido com seção `.iopmod`. | `pack_elf_to_irx(&elf, &IrxPackConfig::default())?` |
| `verify_irx_bytes(irx)` | Valida instruções MIPS I, relocations `HI16`/`LO16` e simula relocação dinâmica. | `let rep = verify_irx_bytes(&bytes)?;` |
| `IopModHeader` / `IrxPackStats` / `IrxVerifyReport` | Metadados de módulo, estatísticas de empacotamento e relatório de verificação. | `println!("{:?}", rep);` |

---

> 🔗 **Veja também:** [Arquitetura & Hardware](../architecture.md) · [Sistema, Arquivos & Archives](system-fs-archive.md) · [Rede & TLS 1.3](network-and-tls.md) · [Índice da API](README.md)
