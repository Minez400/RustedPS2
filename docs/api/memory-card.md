# 💾 Memory Card & Saves (`ps2::mc`)

`🌍 No prelude` (`SaveSlot`, `SaveBackend`, `SaveError`, `save_slot`, `load_slot`, `probe_mc_port`, `crc32_ieee`) · Baixo nível: `use ps2::mc::{McPort, McIconSys, McSaveFile, write_cube_icon, write_static_icon};`

Persistência completa em **Memory Card (`mc0:` / `mc1:`)** com cabeçalho versionado `R2SV`, integridade **CRC32 IEEE**, criação automática de **`icon.sys` (Shift-JIS)** + **ícone 3D `.ico`** para o navegador oficial do PlayStation 2, e fallback automático para `host:` no PCSX2.

---

## 💡 Quando Usar

- Salvar recordes, configurações e progresso do jogador no Memory Card real ou emulado (`SaveSlot`).
- Exibir um ícone 3D personalizado (cubo colorido ou `.ico` voxel customizado) no Browser do PS2.
- Detectar se há Memory Card inserido e espaço livre (`probe_mc_port` / `McPort`).
- Manipular arquivos arbitrários diretamente via SIFRPC (`XMCSERV` / `MCSERV`).

---

## 🎯 Exemplo de Uso

```rust
use ps2::prelude::*;

// Ícone 3D customizado opcional embutido em tempo de compilação
static MY_ICON: &[u8] = include_bytes!("my_game.ico");

let slot = SaveSlot::new("BASCUS-99100GAME")
    .title("Meu Jogo PS2", "Progresso")
    .icon_color([72, 204, 255, 255])
    .icon_bytes(MY_ICON); // opcional: se omitido, gera cubo 3D automático

// Salva payload com versão de schema = 2 (CRC32 + R2SV automático)
match slot.save(2, &highscore.to_le_bytes()) {
    Ok(SaveBackend::Mc0) => { /* salvo em mc0: */ }
    Ok(SaveBackend::Mc1) => { /* salvo em mc1: */ }
    Ok(SaveBackend::Host) => { /* fallback host: no PCSX2 */ }
    Err(_e) => {}
}

// Carrega qualquer versão para permitir migração segura
let mut buf = [0u8; 32];
if let Ok((version, len, _backend)) = slot.load_any(&mut buf) {
    if version >= 1 && len >= 4 {
        let score = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
        let _ = score;
    }
}
```

---

## 📖 Referência da API

### API de Alto Nível (`SaveSlot`, `save_slot`, `load_slot`)

| Função / Método | Descrição | Exemplo Rápido |
|---|---|---|
| `SaveSlot::new(slot_id)` | Cria configuração de save para o diretório `slot_id` (ex.: `"BASCUS-99100GAME"`). | `SaveSlot::new("BASCUS-99100DEMO")` |
| `.title(line1, line2)` | Define as 2 linhas de título gravadas em `icon.sys` (Shift-JIS no Browser do PS2). | `.title("Dino Runner", "Recorde")` |
| `.icon_color([r, g, b, a])` | Cor base do cubo 3D automático caso `.icon_bytes` não seja usado. | `.icon_color([64, 200, 255, 255])` |
| `.icon_bytes(bytes: &'static [u8])` | Embute um arquivo `.ico` 3D customizado (substitui automaticamente se o tamanho mudar). | `.icon_bytes(include_bytes!("dino.ico"))` |
| `.save(version, payload) -> Result<SaveBackend, SaveError>` | Tenta `mc0:` → `mc1:` → `host:`, gravando `icon.sys`, `icon.ico` e `save.bin` com CRC32. | `slot.save(1, &data)?` |
| `.load(expected_version, &mut out) -> Result<(usize, SaveBackend), SaveError>` | Carrega e valida CRC32 + versão exata (retorna `VersionMismatch` se divergir). | `slot.load(1, &mut buf)?` |
| `.load_any(&mut out) -> Result<(u16, usize, SaveBackend), SaveError>` | Carrega qualquer versão válida retornando `(version, len, backend)` para migração. | `let (v, n, _) = slot.load_any(&mut buf)?;` |
| `save_slot(id, ver, data)` / `load_slot(id, ver, buf)` | Atalhos funcionais sem builder usando título e ícone padrão. | `save_slot("BASCUS-99001", 1, &bytes)?;` |
| `probe_mc_port(McPort::SLOT0)` | Sonda o slot de Memory Card (`McCardInfo`: tipo, formato, clusters livres). | `probe_mc_port(McPort::SLOT0)` |
| `crc32_ieee(data) -> u32` | Calcula CRC32 IEEE 802.3 padrão zero-alloc. | `let crc = crc32_ieee(&payload);` |

### Tipos de Status (`SaveBackend` & `SaveError`)

| Tipo | Variantes |
|---|---|
| `SaveBackend` | `Mc0`, `Mc1`, `Host` |
| `SaveError` | `InvalidSlotId`, `BufferTooSmall`, `NotFound`, `CorruptedCrc`, `VersionMismatch { expected, found }`, `IoFailed` |

### Controle Direto (`ps2::mc`)

| Tipo / Função | Descrição | Exemplo Rápido |
|---|---|---|
| `McPort::SLOT0` / `McPort::SLOT1` | Representa `mc0:` e `mc1:`; métodos `.init()`, `.open(path, flags)`, `.mkdir(path)`, `.write_save_icon(dir, &sys, ico)`. | `let mc = McPort::SLOT0; mc.init()?;` |
| `McIconSys::new(title, icon_filename)` | Gera os 964 bytes oficiais de `icon.sys` com conversão automática para Shift-JIS. | `McIconSys::new("MEU JOGO\nSAVE", "icon.ico")` |
| `write_cube_icon(rgba, tex_opt, &mut buf)` | Gera malha de cubo 3D + textura `128×128` (`A1B5G5R5`) em ~34 KB. | `let n = write_cube_icon(col, None, &mut buf)?;` |
| `write_static_icon(...)` | Gera arquivo `.ico` 3D estático a partir de vértices/normais customizados. | `write_static_icon(&verts, &tex, &mut buf)` |
| `McSaveFile` | Handle RAII retornado por `mc.open(...)` com `read`, `write_all`, `seek` (fecha no `Drop`). | `f.write_all(b"DATA")?;` |

> **Dica de Stack:** Buffers de `.ico` (~36 KB) nunca devem ser alocados na stack do EE; use `static` ou `SaveSlot` (que já usa scratch estático interno).

---

> 🔗 **Veja também:** [Sistema & Arquivos](system-fs-archive.md) · [UI de Console](ui.md) · [Índice da API](README.md)
