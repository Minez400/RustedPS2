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
