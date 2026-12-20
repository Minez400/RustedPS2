//! Zero-allocation `#![no_std]` asset lookup over mounted `.rpak` archives (embedded / host / cdrom0).

use ps2_formats::{fnv1a_64, AssetKind};
use ps2_io::vfs::RpakSliceReader;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RpakLookupError {
    NotMounted,
    InvalidArchive,
    NotFound,
    WrongKind,
}

/// Looks up raw asset bytes by virtual relative path (e.g. `"sprites/hero.png"`) inside `.rpak`.
#[inline]
pub fn lookup_asset_by_name<'a>(
    rpak_bytes: Option<&'a [u8]>,
    name: &str,
    expected_kind: Option<AssetKind>,
) -> Result<(&'a [u8], AssetKind), RpakLookupError> {
    lookup_asset_by_hash(rpak_bytes, fnv1a_64(name), expected_kind)
}

/// Looks up raw asset bytes by FNV-1a 64-bit hash inside a mounted `.rpak` archive slice.
pub fn lookup_asset_by_hash(
    rpak_bytes: Option<&[u8]>,
    hash: u64,
    expected_kind: Option<AssetKind>,
) -> Result<(&[u8], AssetKind), RpakLookupError> {
    let raw = rpak_bytes.ok_or(RpakLookupError::NotMounted)?;
    let reader = RpakSliceReader::parse(raw).map_err(|_| RpakLookupError::InvalidArchive)?;
    let (slice, entry) = reader
        .find_by_hash(hash)
        .map_err(|_| RpakLookupError::NotFound)?;
    if let Some(expected) = expected_kind {
        if entry.kind != expected {
            return Err(RpakLookupError::WrongKind);
        }
    }
    Ok((slice, entry.kind))
}

fn try_candidate<'a>(
    reader: &RpakSliceReader<'a>,
    candidate: &str,
    expected_kind: Option<AssetKind>,
) -> Option<(u64, &'a [u8], AssetKind)> {
    let hash = fnv1a_64(candidate);
    let (slice, entry) = reader.find_by_hash(hash).ok()?;
    if let Some(expected) = expected_kind {
        if entry.kind != expected {
            return None;
        }
    }
    Some((hash, slice, entry.kind))
}

fn alt_extensions_for(kind: Option<AssetKind>) -> &'static [&'static str] {
    match kind {
        Some(AssetKind::Texture) => &[".png", ".jpg", ".jpeg", ".bmp", ".tga", ".ps2tex"],
        Some(AssetKind::Font) => &[".ttf", ".otf", ".ps2font"],
        Some(AssetKind::Mesh) => &[".glb", ".gltf", ".ps2mesh"],
        Some(AssetKind::AudioVag) => &[".wav", ".vag"],
        _ => &[
            ".png", ".ttf", ".glb", ".wav", ".ps2tex", ".ps2font", ".ps2mesh", ".vag",
        ],
    }
}

/// Resolves an `.rpak` asset by virtual path with zero heap allocation, supporting exact matches,
/// normalized `assets/` / `./` prefixes, and cooked/source extension aliases (e.g. `.ps2tex` <-> `.png`).
pub fn lookup_asset_with_aliases<'a>(
    rpak_bytes: Option<&'a [u8]>,
    name: &str,
    expected_kind: Option<AssetKind>,
) -> Result<(u64, &'a [u8], AssetKind), RpakLookupError> {
    let raw = rpak_bytes.ok_or(RpakLookupError::NotMounted)?;
    let reader = RpakSliceReader::parse(raw).map_err(|_| RpakLookupError::InvalidArchive)?;

    let exact_hash = fnv1a_64(name);
    if let Ok((slice, entry)) = reader.find_by_hash(exact_hash) {
        if let Some(expected) = expected_kind {
            if entry.kind != expected {
                return Err(RpakLookupError::WrongKind);
            }
        }
        return Ok((exact_hash, slice, entry.kind));
    }

    let mut norm_buf = [0u8; 160];
    let name_bytes = name.as_bytes();
    if name_bytes.len() <= norm_buf.len() {
        for (i, &b) in name_bytes.iter().enumerate() {
            norm_buf[i] = if b == b'\\' { b'/' } else { b };
        }
        if let Ok(mut norm) = core::str::from_utf8(&norm_buf[..name_bytes.len()]) {
            norm = norm.trim_start_matches("./");
            if let Some(stripped) = norm.strip_prefix("assets/") {
                norm = stripped;
            }
            if !norm.is_empty() && norm != name {
                if let Some(hit) = try_candidate(&reader, norm, expected_kind) {
                    return Ok(hit);
                }
            }

            let file_part = norm.rsplit('/').next().unwrap_or(norm);
            let stem = if let Some((prefix, _ext)) = norm.rsplit_once('.') {
                if file_part.contains('.') {
                    prefix
                } else {
                    norm
                }
            } else {
                norm
            };

            let stem_bytes = stem.as_bytes();
            let mut alias_buf = [0u8; 160];
            for ext in alt_extensions_for(expected_kind) {
                let ext_bytes = ext.as_bytes();
                let total = stem_bytes.len() + ext_bytes.len();
                if total <= alias_buf.len() {
                    alias_buf[..stem_bytes.len()].copy_from_slice(stem_bytes);
                    alias_buf[stem_bytes.len()..total].copy_from_slice(ext_bytes);
                    if let Ok(cand) = core::str::from_utf8(&alias_buf[..total]) {
                        if let Some(hit) = try_candidate(&reader, cand, expected_kind) {
                            return Ok(hit);
                        }
                    }
                }
            }
        }
    }

    Err(RpakLookupError::NotFound)
}
