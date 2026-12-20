//! Inspect `.elf`, `.rpak`, `.ps2tex`, and `.ps2mesh` artifacts from the CLI (`rps2 inspect`).

use std::fmt::Write;
use std::fs;
use std::path::Path;

use ps2_elf_check::verify_elf_bytes;
use ps2_formats::{
    Ps2FontHeader, Ps2MeshHeader, Ps2TexHeader, RpakEntry, RpakHeader, MAGIC_PS2FONT,
    MAGIC_PS2MESH, MAGIC_PS2TEX, MAGIC_RPAK,
};
use ps2_irx::format::ET_IOP_IRX;
use ps2_irx::verify_irx_bytes;

pub fn run_inspect(path: &Path) -> Result<String, String> {
    let bytes =
        fs::read(path).map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
    inspect_bytes(path, &bytes)
}

pub fn inspect_bytes(path: &Path, bytes: &[u8]) -> Result<String, String> {
    if bytes.starts_with(b"\x7FELF") {
        if bytes.len() >= 18 && u16::from_le_bytes([bytes[16], bytes[17]]) == ET_IOP_IRX {
            let rep = verify_irx_bytes(bytes).map_err(|e| e.to_string())?;
            return Ok(format!(
                "IRX {} ({} bytes): mod='{}' v{}.{:02}, entry=0x{:04X}, text=0x{:X}, data=0x{:X}, bss=0x{:X}, insns={}, relocs={}, imports={}, exports={}, check=PASS (R3000A MIPS1 safe)",
                path.display(),
                rep.total_bytes,
                rep.header.name,
                rep.header.version_bcd >> 8,
                rep.header.version_bcd & 0xFF,
                rep.header.entry,
                rep.header.text_size,
                rep.header.data_size,
                rep.header.bss_size,
                rep.instruction_count,
                rep.reloc_count,
                rep.import_tables,
                rep.export_tables,
            ));
        }
        let rep = verify_elf_bytes(bytes).map_err(|e| e.to_string())?;
        let status = if rep.is_clean() {
            "PASS (R5900 hardware safe)".to_string()
        } else {
            format!("FAIL ({} violations)", rep.violations.len())
        };
        return Ok(format!(
            "ELF {} ({} bytes): entry=0x{:08X}, insns={}, f32_ops={}, nop_loops={}, check={status}",
            path.display(),
            bytes.len(),
            rep.entry_point,
            rep.instructions_scanned,
            rep.single_float_insns,
            rep.short_loops_with_nop_delay
        ));
    }

    if bytes.starts_with(&MAGIC_RPAK) {
        let hdr = RpakHeader::from_le_bytes(bytes)
            .map_err(|e| format!("invalid RPAK header in '{}': {e:?}", path.display()))?;
        let mut out = format!(
            "RPAK {} ({} bytes): {} entries, sector_align={}",
            path.display(),
            bytes.len(),
            hdr.entry_count,
            hdr.sector_alignment
        );
        let max_show = (hdr.entry_count as usize).min(24);
        for i in 0..max_show {
            let off = RpakHeader::SIZE + i * RpakEntry::SIZE;
            let Some(slice) = bytes.get(off..off + RpakEntry::SIZE) else {
                break;
            };
            if let Ok(ent) = RpakEntry::from_le_bytes(slice) {
                let _ = write!(
                    out,
                    "\n  [{i:02}] hash=0x{:016X} kind={:?} off={} size={}",
                    ent.name_hash, ent.kind, ent.offset_bytes, ent.size_bytes
                );
            }
        }
        return Ok(out);
    }

    if bytes.starts_with(&MAGIC_PS2TEX) {
        let hdr = Ps2TexHeader::from_le_bytes(bytes)
            .map_err(|e| format!("invalid PS2TEX header in '{}': {e:?}", path.display()))?;
        return Ok(format!(
            "PS2TEX {} ({} bytes): {}x{} {:?} swizzled={} mips={}",
            path.display(),
            bytes.len(),
            hdr.width,
            hdr.height,
            hdr.psm,
            hdr.swizzled != 0,
            hdr.mip_levels
        ));
    }

    if bytes.starts_with(&MAGIC_PS2MESH) {
        let hdr = Ps2MeshHeader::from_le_bytes(bytes)
            .map_err(|e| format!("invalid PS2MESH header in '{}': {e:?}", path.display()))?;
        return Ok(format!(
            "PS2MESH {} ({} bytes): verts={} vu_chunks={} materials={}",
            path.display(),
            bytes.len(),
            hdr.vertex_count,
            hdr.vu_chunk_count,
            hdr.material_count
        ));
    }

    if bytes.starts_with(&MAGIC_PS2FONT) {
        let hdr = Ps2FontHeader::from_le_bytes(bytes)
            .map_err(|e| format!("invalid PS2FONT header in '{}': {e:?}", path.display()))?;
        return Ok(format!(
            "PS2FONT {} ({} bytes): glyphs={} px_height={} line_height={} ascent={}",
            path.display(),
            bytes.len(),
            hdr.glyph_count,
            hdr.pixel_height,
            hdr.line_height,
            hdr.ascent
        ));
    }

    Err(format!(
        "unrecognized PS2 artifact magic in '{}' ({} bytes)",
        path.display(),
        bytes.len()
    ))
}
