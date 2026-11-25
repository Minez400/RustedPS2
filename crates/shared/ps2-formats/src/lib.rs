#![no_std]

pub mod alignment;
pub mod color;
pub mod header;

pub use alignment::{Align16, Qword};
pub use color::{PixelStorageMode, Rgba32};
pub use header::{
    FormatError, Ps2MeshHeader, Ps2TexHeader, RpakHeader, FORMAT_VERSION, MAGIC_PS2MESH,
    MAGIC_PS2TEX, MAGIC_RPAK,
};
