# Memory Card & Saves (`ps2::mc`)

`In prelude` (`SaveSlot`, `SaveBackend`, `SaveError`, `save_slot`, `load_slot`, `probe_mc_port`, `crc32_ieee`) · Low-level: `use ps2::mc::{McPort, McIconSys, McSaveFile, write_cube_icon, write_static_icon};`

Full **Memory Card (`mc0:` / `mc1:`)** persistence with versioned `R2SV` headers, **CRC32 IEEE** integrity checks, automatic **`icon.sys` (Shift-JIS)** + **3D `.ico`** generation for the official PS2 Browser, and automatic `host:` fallback in PCSX2.

---

## When to Use

- Persist high scores, settings, and player progress on real or emulated Memory Cards (`SaveSlot`).
- Display a custom 3D icon (colored cube or voxel `.ico` mesh) inside the PS2 Browser.
- Detect inserted cards and free clusters (`probe_mc_port` / `McPort`).
- Manipulate arbitrary files directly over SIFRPC (`XMCSERV` / `MCSERV`).

---

## Example

```rust
use ps2::prelude::*;

// Optional custom 3D icon embedded at compile time
static MY_ICON: &[u8] = include_bytes!("my_game.ico");

let slot = SaveSlot::new("BASCUS-99100GAME")
    .title("My PS2 Game", "Progress")
    .icon_color([72, 204, 255, 255])
    .icon_bytes(MY_ICON); // optional: generates a 3D cube automatically when omitted

// Save payload with schema version = 2 (CRC32 + R2SV framing included)
match slot.save(2, &highscore.to_le_bytes()) {
    Ok(SaveBackend::Mc0) => { /* saved to mc0: */ }
    Ok(SaveBackend::Mc1) => { /* saved to mc1: */ }
    Ok(SaveBackend::Host) => { /* fallback to host: on PCSX2 */ }
    Err(_e) => {}
}

// Load any valid version to support smooth schema migrations
let mut buf = [0u8; 32];
if let Ok((version, len, _backend)) = slot.load_any(&mut buf) {
    if version >= 1 && len >= 4 {
        let score = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
        let _ = score;
    }
}
```

---

## API Reference

### High-Level API (`SaveSlot`, `save_slot`, `load_slot`)

| Function / Method | Description | Quick Example |
|---|---|---|
| `SaveSlot::new(slot_id)` | Creates a save configuration for directory `slot_id` (e.g. `"BASCUS-99100GAME"`). | `SaveSlot::new("BASCUS-99100DEMO")` |
| `.title(line1, line2)` | Sets the 2 title lines written to `icon.sys` (Shift-JIS in the PS2 Browser). | `.title("Dino Runner", "Highscore")` |
| `.icon_color([r, g, b, a])` | Base color of the automatic 3D cube when `.icon_bytes` is omitted. | `.icon_color([64, 200, 255, 255])` |
| `.icon_bytes(bytes: &'static [u8])` | Embeds a custom 3D `.ico` file (auto-replaces existing file if size differs). | `.icon_bytes(include_bytes!("dino.ico"))` |
| `.save(version, payload) -> Result<SaveBackend, SaveError>` | Tries `mc0:` → `mc1:` → `host:`, writing `icon.sys`, `icon.ico`, and CRC32 `save.bin`. | `slot.save(1, &data)?` |
| `.load(expected_version, &mut out) -> Result<(usize, SaveBackend), SaveError>` | Loads and validates CRC32 + exact version (`VersionMismatch` if different). | `slot.load(1, &mut buf)?` |
| `.load_any(&mut out) -> Result<(u16, usize, SaveBackend), SaveError>` | Loads any valid version returning `(version, len, backend)` for migration. | `let (v, n, _) = slot.load_any(&mut buf)?;` |
| `save_slot(id, ver, data)` / `load_slot(id, ver, buf)` | Functional shortcuts using default title and cube icon. | `save_slot("BASCUS-99001", 1, &bytes)?;` |
| `probe_mc_port(McPort::SLOT0)` | Probes a Memory Card slot (`McCardInfo`: type, formatted flag, free clusters). | `probe_mc_port(McPort::SLOT0)` |
| `crc32_ieee(data) -> u32` | Zero-alloc standard IEEE 802.3 CRC32. | `let crc = crc32_ieee(&payload);` |

### Status Types (`SaveBackend` & `SaveError`)

| Type | Variants |
|---|---|
| `SaveBackend` | `Mc0`, `Mc1`, `Host` |
| `SaveError` | `InvalidSlotId`, `BufferTooSmall`, `NotFound`, `CorruptedCrc`, `VersionMismatch { expected, found }`, `IoFailed` |

### Low-Level Control (`ps2::mc`)

| Type / Function | Description | Quick Example |
|---|---|---|
| `McPort::SLOT0` / `McPort::SLOT1` | Represents `mc0:` and `mc1:` (`.init()`, `.open(path, flags)`, `.mkdir(path)`, `.write_save_icon(dir, &sys, ico)`). | `let mc = McPort::SLOT0; mc.init()?;` |
| `McIconSys::new(title, icon_filename)` | Generates the official 964-byte `icon.sys` with Shift-JIS conversion. | `McIconSys::new("MY GAME\nSAVE", "icon.ico")` |
| `write_cube_icon(rgba, tex_opt, &mut buf)` | Builds a 3D cube mesh + `128×128` (`A1B5G5R5`) texture (~34 KB). | `let n = write_cube_icon(col, None, &mut buf)?;` |
| `write_static_icon(...)` | Writes a custom static 3D `.ico` file from vertices/normals. | `write_static_icon(&verts, &tex, &mut buf)` |
| `McSaveFile` | RAII handle returned by `mc.open(...)` with `read`, `write_all`, `seek` (closes on `Drop`). | `f.write_all(b"DATA")?;` |

> **Stack Tip:** `.ico` buffers (~36 KB) must never live on the EE stack; use `static` or `SaveSlot` (which manages internal static scratch storage).

---

> **See also:** [System & Files](system-fs-archive.md) · [Console UI](ui.md) · [API Index](README.md)
