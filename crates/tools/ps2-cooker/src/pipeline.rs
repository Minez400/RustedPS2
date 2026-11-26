//! Pyrite64-inspired incremental project asset pipeline (`assets/` -> `target/cooked/data.rpak`).
//!
//! Scans `assets/` deterministically, recooks only modified PNG/JPG/BMP/TGA, TTF/OTF, GLB/GLTF,
//! and WAV files using high-resolution mtime+size caching, and packs a 2048-byte DVD-aligned
//! `.rpak` archive.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use ps2_formats::{fnv1a_64, AssetKind, RpakHeader, DVD_SECTOR_BYTES};

use crate::audio::cook_wav_file_to_vag;
use crate::font::cook_ttf_file_to_ps2font;
use crate::mesh::cook_gltf_file_to_ps2mesh;
use crate::rpak::{pack_rpak, RpakInput};
use crate::texture::{
    cook_rgba_to_ps2tex_npot, TextureCookOptions, TextureTargetFormat,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipelineOptions {
    pub font_pixel_height: u16,
    pub font_use_psmt4: bool,
    pub auto_texture_format: bool,
}

impl Default for PipelineOptions {
    fn default() -> Self {
        Self {
            font_pixel_height: 20,
            font_use_psmt4: true,
            auto_texture_format: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PipelineReport {
    pub cooked_count: usize,
    pub reused_count: usize,
    pub total_assets: usize,
    pub rpak_path: PathBuf,
    pub rpak_bytes_len: usize,
}

struct CachedStamp {
    size: u64,
    mtime_nanos: u128,
    kind_raw: u32,
    cache_file: String,
}

fn collect_files_sorted(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    if !dir.is_dir() {
        return Ok(());
    }
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("failed to scan assets '{}': {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_sorted(root, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
    Ok(())
}

fn load_manifest(path: &Path) -> HashMap<String, CachedStamp> {
    let mut map = HashMap::new();
    let Ok(text) = fs::read_to_string(path) else {
        return map;
    };
    for line in text.lines() {
        let mut parts = line.split('\t');
        let (Some(rel), Some(sz), Some(mt), Some(kind), Some(cf)) =
            (parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (Ok(size), Ok(mtime_nanos), Ok(kind_raw)) =
            (sz.parse::<u64>(), mt.parse::<u128>(), kind.parse::<u32>())
        else {
            continue;
        };
        map.insert(
            rel.to_string(),
            CachedStamp {
                size,
                mtime_nanos,
                kind_raw,
                cache_file: cf.to_string(),
            },
        );
    }
    map
}

fn classify_and_cook(path: &Path, opts: PipelineOptions) -> Result<(AssetKind, Vec<u8>), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" | "bmp" | "tga" | "jpg" | "jpeg" => {
            let img = image::open(path)
                .map_err(|e| format!("failed to decode image '{}': {e}", path.display()))?
                .to_rgba8();
            let (w, h) = img.dimensions();
            let w16 = u16::try_from(w).map_err(|_| format!("image width {w} exceeds u16"))?;
            let h16 = u16::try_from(h).map_err(|_| format!("image height {h} exceeds u16"))?;
            let fmt = if opts.auto_texture_format {
                TextureTargetFormat::Auto
            } else {
                TextureTargetFormat::Fixed(ps2_formats::PixelStorageMode::Psmt8)
            };
            let cooked = cook_rgba_to_ps2tex_npot(
                img.as_raw(),
                w16,
                h16,
                TextureCookOptions::default(),
                fmt,
            )?;
            Ok((AssetKind::Texture, cooked.to_bytes()))
        }
        "ttf" | "otf" => {
            let cooked = cook_ttf_file_to_ps2font(path, opts.font_pixel_height, opts.font_use_psmt4)?;
            Ok((AssetKind::Font, cooked.bytes))
        }
        "glb" | "gltf" => {
            let cooked = cook_gltf_file_to_ps2mesh(path)?;
            Ok((AssetKind::Mesh, cooked.to_bytes()))
        }
        "wav" => {
            let vag = cook_wav_file_to_vag(path, false)?;
            Ok((AssetKind::AudioVag, vag))
        }
        "ps2tex" => Ok((AssetKind::Texture, fs::read(path).map_err(|e| e.to_string())?)),
        "ps2font" => Ok((AssetKind::Font, fs::read(path).map_err(|e| e.to_string())?)),
        "ps2mesh" => Ok((AssetKind::Mesh, fs::read(path).map_err(|e| e.to_string())?)),
        "vag" => Ok((AssetKind::AudioVag, fs::read(path).map_err(|e| e.to_string())?)),
        "ps2scene" => Ok((AssetKind::Scene, fs::read(path).map_err(|e| e.to_string())?)),
        _ => Ok((AssetKind::Raw, fs::read(path).map_err(|e| e.to_string())?)),
    }
}

/// Incrementally cooks `<project_dir>/assets/*` and writes `<project_dir>/target/cooked/data.rpak`.
pub fn cook_project_assets(
    project_dir: &Path,
    opts: PipelineOptions,
) -> Result<PipelineReport, String> {
    let assets_dir = project_dir.join("assets");
    let cooked_root = project_dir.join("target/cooked");
    let cache_dir = cooked_root.join("cache");
    let manifest_path = cooked_root.join(".cook_manifest.tsv");
    let rpak_path = cooked_root.join("data.rpak");

    fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;

    let mut files = Vec::new();
    collect_files_sorted(&assets_dir, &assets_dir, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let prev_manifest = load_manifest(&manifest_path);
    let mut next_manifest_lines = Vec::with_capacity(files.len());
    let mut rpak_inputs = Vec::with_capacity(files.len());
    let mut cooked_count = 0usize;
    let mut reused_count = 0usize;

    for (rel, full_path) in &files {
        let meta = fs::metadata(full_path)
            .map_err(|e| format!("failed to stat '{}': {e}", full_path.display()))?;
        let size = meta.len();
        let mtime_nanos = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);

        let hash = fnv1a_64(rel);
        let cache_file_name = format!("{hash:016x}.bin");
        let cache_file_path = cache_dir.join(&cache_file_name);

        let cached_ok = prev_manifest
            .get(rel)
            .filter(|s| {
                s.size == size
                    && s.mtime_nanos == mtime_nanos
                    && s.cache_file == cache_file_name
                    && cache_file_path.is_file()
            })
            .and_then(|s| AssetKind::from_u32(s.kind_raw));

        let (kind, payload) = if let Some(kind) = cached_ok {
            let bytes = fs::read(&cache_file_path).map_err(|e| e.to_string())?;
            reused_count += 1;
            (kind, bytes)
        } else {
            let (kind, bytes) = classify_and_cook(full_path, opts)?;
            fs::write(&cache_file_path, &bytes)
                .map_err(|e| format!("failed to write cache '{}': {e}", cache_file_path.display()))?;
            cooked_count += 1;
            (kind, bytes)
        };

        next_manifest_lines.push(format!(
            "{rel}\t{size}\t{mtime_nanos}\t{}\t{cache_file_name}",
            kind as u32
        ));
        rpak_inputs.push(RpakInput {
            virtual_path: rel.clone(),
            kind,
            data: payload,
        });
    }

    let rpak_bytes = if rpak_inputs.is_empty() {
        let mut empty = vec![0u8; DVD_SECTOR_BYTES as usize];
        let hdr = RpakHeader::new(0, DVD_SECTOR_BYTES).to_le_bytes();
        empty[..RpakHeader::SIZE].copy_from_slice(&hdr);
        empty
    } else {
        pack_rpak(&rpak_inputs)?
    };

    fs::write(&rpak_path, &rpak_bytes)
        .map_err(|e| format!("failed to write '{}': {e}", rpak_path.display()))?;
    fs::write(&manifest_path, next_manifest_lines.join("\n"))
        .map_err(|e| format!("failed to write '{}': {e}", manifest_path.display()))?;

    Ok(PipelineReport {
        cooked_count,
        reused_count,
        total_assets: files.len(),
        rpak_path,
        rpak_bytes_len: rpak_bytes.len(),
    })
}
