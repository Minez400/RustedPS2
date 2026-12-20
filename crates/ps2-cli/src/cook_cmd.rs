use std::fs;
use std::path::{Path, PathBuf};

use ps2_cooker::audio::cook_wav_file_to_vag;
use ps2_cooker::font::cook_ttf_file_to_ps2font;
use ps2_cooker::iso::{build_ps2_iso, IsoFile, Ps2IsoConfig, Ps2VideoStandard};
use ps2_cooker::mesh::cook_gltf_file_to_ps2mesh;
use ps2_cooker::pipeline::{cook_project_assets, PipelineOptions};
use ps2_cooker::rpak::{pack_rpak, RpakInput};
use ps2_cooker::texture::{cook_image_file_to_ps2tex, TextureCookOptions};
use ps2_formats::{AssetKind, PixelStorageMode};

fn parse_psm(psm: &str) -> Result<PixelStorageMode, String> {
    match psm.to_ascii_lowercase().as_str() {
        "psmt8" => Ok(PixelStorageMode::Psmt8),
        "psmt4" => Ok(PixelStorageMode::Psmt4),
        "psmct32" => Ok(PixelStorageMode::Psmct32),
        other => Err(format!(
            "unknown --psm '{other}' (expected psmt8, psmt4, or psmct32)"
        )),
    }
}

/// Auto-detects asset type by extension (or cooks a whole project's `assets/` directory into `data.rpak`).
pub fn run_cook_auto(
    input: &Path,
    output: Option<&Path>,
    psm: Option<&str>,
    looping: bool,
    size: u16,
) -> Result<String, String> {
    if input.is_dir() {
        let mut opts = PipelineOptions {
            font_pixel_height: size.max(8),
            ..PipelineOptions::default()
        };
        if let Some(psm_str) = psm {
            let target_psm = parse_psm(psm_str)?;
            opts.auto_texture_format = false;
            opts.fixed_texture_psm = Some(target_psm);
            opts.font_use_psmt4 = target_psm == PixelStorageMode::Psmt4;
        }
        let rep = cook_project_assets(input, opts)?;
        return Ok(format!(
            "Cooked project assets -> {} ({} cooked, {} cached, {} total)",
            rep.rpak_path.display(),
            rep.cooked_count,
            rep.reused_count,
            rep.total_assets
        ));
    }
    let ext = input
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let out_for = |new_ext: &str| -> PathBuf {
        output
            .map(Path::to_path_buf)
            .unwrap_or_else(|| input.with_extension(new_ext))
    };
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "bmp" | "tga" => {
            run_cook_tex(input, &out_for("ps2tex"), psm.unwrap_or("psmt8"))
        }
        "glb" | "gltf" => run_cook_mesh(input, &out_for("ps2mesh")),
        "wav" => run_cook_audio(input, &out_for("vag"), looping),
        "ttf" | "otf" => run_cook_font(input, &out_for("ps2font"), size),
        other => Err(format!(
            "unsupported asset extension '.{other}' (supported: png/jpg/bmp/tga, glb/gltf, wav, ttf/otf, or a project directory)"
        )),
    }
}

fn write_bytes_with_parents(output: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "failed to create output directory '{}': {e}",
                parent.display()
            )
        })?;
    }
    fs::write(output, bytes).map_err(|e| format!("failed to write '{}': {e}", output.display()))
}

pub fn run_cook_tex(input: &Path, output: &Path, psm: &str) -> Result<String, String> {
    let target_psm = parse_psm(psm)?;
    let cooked = cook_image_file_to_ps2tex(
        input,
        TextureCookOptions {
            target_psm,
            swizzle: target_psm == PixelStorageMode::Psmt8,
        },
    )?;
    let bytes = cooked.to_bytes();
    write_bytes_with_parents(output, &bytes)?;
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
    write_bytes_with_parents(output, &bytes)?;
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
    write_bytes_with_parents(output, &vag)?;
    Ok(format!(
        "Cooked SPU2 ADPCM audio {} (looping={}, {} bytes)",
        output.display(),
        looping,
        vag.len()
    ))
}

pub fn run_cook_font(input: &Path, output: &Path, size: u16) -> Result<String, String> {
    let cooked = cook_ttf_file_to_ps2font(input, size, true)?;
    write_bytes_with_parents(output, &cooked.bytes)?;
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
    write_bytes_with_parents(output, &archive)?;
    Ok(format!(
        "Packed {} ({} assets, {} bytes, 2048B DVD-aligned)",
        output.display(),
        rpak_inputs.len(),
        archive.len()
    ))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct IsoExportOptions<'a> {
    pub boot_elf_name: Option<&'a str>,
    pub volume_id: Option<&'a str>,
}

fn sanitize_iso_token(raw: &str, max_len: usize) -> String {
    let s: String = raw
        .trim()
        .strip_suffix(";1")
        .unwrap_or(raw.trim())
        .chars()
        .map(|c| {
            let u = c.to_ascii_uppercase();
            if u.is_ascii_alphanumeric() || u == '.' || u == '_' {
                u
            } else {
                '_'
            }
        })
        .take(max_len)
        .collect();
    s
}

pub fn run_iso(
    boot_elf: &Path,
    output: &Path,
    vmode: &str,
    extra_files: &[PathBuf],
) -> Result<String, String> {
    run_iso_with_options(
        boot_elf,
        output,
        vmode,
        extra_files,
        IsoExportOptions::default(),
    )
}

pub fn run_iso_with_options(
    boot_elf: &Path,
    output: &Path,
    vmode: &str,
    extra_files: &[PathBuf],
    opts: IsoExportOptions<'_>,
) -> Result<String, String> {
    let video_standard = match vmode.to_ascii_lowercase().as_str() {
        "ntsc" => Ps2VideoStandard::Ntsc,
        "pal" => Ps2VideoStandard::Pal,
        other => return Err(format!("unknown --vmode '{other}' (expected ntsc or pal)")),
    };
    let boot_elf_bytes =
        fs::read(boot_elf).map_err(|e| format!("failed to read '{}': {e}", boot_elf.display()))?;
    let report = ps2_elf_check::verify_elf_bytes(&boot_elf_bytes).map_err(|e| {
        format!(
            "boot ELF '{}' failed PS2 ELF validation: {e}",
            boot_elf.display()
        )
    })?;
    if !report.is_clean() {
        let first = report
            .violations
            .first()
            .map(ToString::to_string)
            .unwrap_or_else(|| "R5900 safety violation".to_string());
        return Err(format!(
            "boot ELF '{}' failed R5900 safety check ({} violation(s); first: {first})",
            boot_elf.display(),
            report.violations.len()
        ));
    }
    let boot_elf_name = opts
        .boot_elf_name
        .map(|s| sanitize_iso_token(s, 31))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            boot_elf
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("BOOT.ELF")
                .replace('-', "")
                .to_ascii_uppercase()
        });
    let volume_id = opts
        .volume_id
        .map(|s| sanitize_iso_token(s, 32))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "RUSTEDPS2".to_string());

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
            volume_id,
            boot_elf_name: boot_elf_name.clone(),
            boot_elf_bytes,
            video_standard,
            version: "1.00".into(),
        },
        &iso_extras,
    )?;

    write_bytes_with_parents(output, &iso_bytes)?;
    Ok(format!(
        "Built bootable PS2 ISO {} (BOOT2=cdrom0:\\{};1, {}, {} sectors / {} bytes)",
        output.display(),
        boot_elf_name,
        video_standard.as_str(),
        iso_bytes.len() / 2048,
        iso_bytes.len()
    ))
}
