use std::fs;
use std::path::{Path, PathBuf};

use ps2_cooker::audio::cook_wav_file_to_vag;
use ps2_cooker::font::cook_ttf_file_to_ps2font;
use ps2_cooker::iso::{build_ps2_iso, IsoFile, Ps2IsoConfig, Ps2VideoStandard};
use ps2_cooker::mesh::cook_gltf_file_to_ps2mesh;
use ps2_cooker::rpak::{pack_rpak, RpakInput};
use ps2_cooker::texture::{cook_image_file_to_ps2tex, TextureCookOptions};
use ps2_formats::{AssetKind, PixelStorageMode};

pub fn run_cook_tex(input: &Path, output: &Path, psm: &str) -> Result<String, String> {
    let target_psm = match psm.to_ascii_lowercase().as_str() {
        "psmt8" => PixelStorageMode::Psmt8,
        "psmt4" => PixelStorageMode::Psmt4,
        "psmct32" => PixelStorageMode::Psmct32,
        other => return Err(format!("unknown --psm '{other}' (expected psmt8, psmt4, or psmct32)")),
    };
    let cooked = cook_image_file_to_ps2tex(
        input,
        TextureCookOptions {
            target_psm,
            swizzle: target_psm == PixelStorageMode::Psmt8,
        },
    )?;
    let bytes = cooked.to_bytes();
    fs::write(output, &bytes)
        .map_err(|e| format!("failed to write '{}': {e}", output.display()))?;
    Ok(format!(
        "Cooked texture {} ({}x{}, {:?}, swizzled={}, {} VRAM blocks, {} bytes)",
        output.display(),
        cooked.header.width,
        cooked.header.height,
        cooked.header.psm,
        cooked.header.swizzled != 0,
        cooked.vram_blocks_required(),
        bytes.len()
    ))
}

pub fn run_cook_mesh(input: &Path, output: &Path) -> Result<String, String> {
    let cooked = cook_gltf_file_to_ps2mesh(input)?;
    let bytes = cooked.to_bytes();
    fs::write(output, &bytes)
        .map_err(|e| format!("failed to write '{}': {e}", output.display()))?;
    Ok(format!(
        "Cooked mesh {} ({} strip vertices, {} VU1 chunks, {} bytes)",
        output.display(),
        cooked.header.vertex_count,
        cooked.header.vu_chunk_count,
        bytes.len()
    ))
}

pub fn run_cook_audio(input: &Path, output: &Path, looping: bool) -> Result<String, String> {
    let vag = cook_wav_file_to_vag(input, looping)?;
    fs::write(output, &vag).map_err(|e| format!("failed to write '{}': {e}", output.display()))?;
    Ok(format!(
        "Cooked SPU2 ADPCM audio {} (looping={}, {} bytes)",
        output.display(),
        looping,
        vag.len()
    ))
}

pub fn run_cook_font(input: &Path, output: &Path, size: u16) -> Result<String, String> {
    let cooked = cook_ttf_file_to_ps2font(input, size, true)?;
    fs::write(output, &cooked.bytes)
        .map_err(|e| format!("failed to write '{}': {e}", output.display()))?;
    Ok(format!(
        "Cooked font {} ({} glyphs, {}x{} atlas, {} bytes)",
        output.display(),
        cooked.glyphs.len(),
        cooked.atlas_width,
        cooked.atlas_height,
        cooked.bytes.len()
    ))
}

fn infer_asset_kind(path: &Path) -> AssetKind {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "ps2mesh" => AssetKind::Mesh,
        "ps2tex" => AssetKind::Texture,
        "vag" => AssetKind::AudioVag,
        "ps2scene" => AssetKind::Scene,
        "ps2font" => AssetKind::Font,
        _ => AssetKind::Raw,
    }
}

pub fn run_pack(output: &Path, inputs: &[PathBuf]) -> Result<String, String> {
    if inputs.is_empty() {
        return Err("pack requires at least one input file".into());
    }
    let mut rpak_inputs = Vec::with_capacity(inputs.len());
    for p in inputs {
        let data = fs::read(p).map_err(|e| format!("failed to read '{}': {e}", p.display()))?;
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("invalid file name '{}'", p.display()))?;
        rpak_inputs.push(RpakInput {
            virtual_path: name.to_string(),
            kind: infer_asset_kind(p),
            data,
        });
    }
    let archive = pack_rpak(&rpak_inputs)?;
    fs::write(output, &archive)
        .map_err(|e| format!("failed to write '{}': {e}", output.display()))?;
    Ok(format!(
        "Packed {} ({} assets, {} bytes, 2048B DVD-aligned)",
        output.display(),
        rpak_inputs.len(),
        archive.len()
    ))
}

pub fn run_iso(
    boot_elf: &Path,
    output: &Path,
    vmode: &str,
    extra_files: &[PathBuf],
) -> Result<String, String> {
    let video_standard = match vmode.to_ascii_lowercase().as_str() {
        "ntsc" => Ps2VideoStandard::Ntsc,
        "pal" => Ps2VideoStandard::Pal,
        other => return Err(format!("unknown --vmode '{other}' (expected ntsc or pal)")),
    };
    let boot_elf_bytes =
        fs::read(boot_elf).map_err(|e| format!("failed to read '{}': {e}", boot_elf.display()))?;
    let boot_elf_name = boot_elf
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("BOOT.ELF")
        .replace('-', "")
        .to_ascii_uppercase();

    let mut iso_extras = Vec::with_capacity(extra_files.len());
    for p in extra_files {
        let data = fs::read(p).map_err(|e| format!("failed to read '{}': {e}", p.display()))?;
        let iso_name = p
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("invalid extra file '{}'", p.display()))?
            .to_ascii_uppercase();
        iso_extras.push(IsoFile { iso_name, data });
    }

    let iso_bytes = build_ps2_iso(
        &Ps2IsoConfig {
            volume_id: "RUSTEDPS2".into(),
            boot_elf_name: boot_elf_name.clone(),
            boot_elf_bytes,
            video_standard,
            version: "1.00".into(),
        },
        &iso_extras,
    )?;

    fs::write(output, &iso_bytes)
        .map_err(|e| format!("failed to write '{}': {e}", output.display()))?;
    Ok(format!(
        "Built bootable PS2 ISO {} (BOOT2=cdrom0:\\{};1, {}, {} sectors / {} bytes)",
        output.display(),
        boot_elf_name,
        video_standard.as_str(),
        iso_bytes.len() / 2048,
        iso_bytes.len()
    ))
}
