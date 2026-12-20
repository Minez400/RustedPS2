//! Unified `Archive` streaming facade (`.rpak`, `.tar`, `.zip`) (`ps2::archive`).

pub use ps2_io::archive::{
    ArchiveEntryMeta, ArchiveError, ArchiveKind, MountedArchive as Archive, TarReader,
    ZipStoreReader,
};
pub use ps2_io::deflate::{inflate_gzip, inflate_raw, inflate_zlib, DeflateError};
