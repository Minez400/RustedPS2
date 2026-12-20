#![no_std]
#![forbid(unsafe_code)]

pub mod alignment;
pub mod color;
pub mod font;
pub mod header;
pub mod rpak;
pub mod vertex;

pub use alignment::{Align16, Qword};
pub use color::{PixelStorageMode, Rgba32};
pub use font::{Ps2FontHeader, Ps2FontView, Ps2GlyphMetric, MAGIC_PS2FONT};
pub use header::{
    FormatError, Ps2MeshHeader, Ps2TexHeader, RpakHeader, FORMAT_VERSION, MAGIC_PS2MESH,
    MAGIC_PS2TEX, MAGIC_RPAK,
};
pub use rpak::{
    fnv1a_32, fnv1a_64, AssetKind, RpakEntry, DVD_SECTOR_BYTES, MAGIC_VAGP, VAG_BLOCK_BYTES,
    VAG_HEADER_SIZE, VAG_SAMPLES_PER_BLOCK,
};
pub use vertex::{Ps2VertexPacked, Ps2VuChunkDesc};
