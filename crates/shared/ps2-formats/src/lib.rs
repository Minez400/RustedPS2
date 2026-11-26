#![no_std]

pub mod alignment;
pub mod color;
pub mod font;
pub mod header;
pub mod rpak;
pub mod scene;
pub mod vertex;

pub use alignment::{Align16, Qword};
pub use color::{PixelStorageMode, Rgba32};
pub use font::{Ps2FontHeader, Ps2FontView, Ps2GlyphMetric, MAGIC_PS2FONT};
pub use header::{
    FormatError, Ps2MeshHeader, Ps2TexHeader, RpakHeader, FORMAT_VERSION, MAGIC_PS2MESH,
    MAGIC_PS2TEX, MAGIC_RPAK,
};
pub use rpak::{
    fnv1a_64, AssetKind, RpakEntry, DVD_SECTOR_BYTES, MAGIC_VAGP, VAG_BLOCK_BYTES, VAG_HEADER_SIZE,
    VAG_SAMPLES_PER_BLOCK,
};
pub use scene::{Ps2SceneEntity, Ps2SceneHeader, Ps2SceneLight, MAGIC_PS2SCENE};
pub use vertex::{Ps2VertexPacked, Ps2VuChunkDesc};
