//! Shared binary `.ps2scene` (`PS2S`) contract between `ps2-engine` (PS2) and `RustedPS2 Studio` (PC).

use crate::color::Rgba32;
use crate::header::{FormatError, FORMAT_VERSION};

pub const MAGIC_PS2SCENE: [u8; 4] = *b"PS2S";

/// 32-byte `.ps2scene` binary file header.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ps2SceneHeader {
    pub magic: [u8; 4],
    pub version: u16,
    pub entity_count: u16,
    pub light_count: u16,
    pub flags: u16,
    pub clear_color: Rgba32,
    pub ambient_rgb: [f32; 3],
    pub reserved: u32,
}

impl Ps2SceneHeader {
    pub const SIZE: usize = 32;

    pub const fn new(
        entity_count: u16,
        light_count: u16,
        clear_color: Rgba32,
        ambient_rgb: [f32; 3],
    ) -> Self {
        Self {
            magic: MAGIC_PS2SCENE,
            version: FORMAT_VERSION,
            entity_count,
            light_count,
            flags: 0,
            clear_color,
            ambient_rgb,
            reserved: 0,
        }
    }

    pub fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[0..4].copy_from_slice(&self.magic);
        out[4..6].copy_from_slice(&self.version.to_le_bytes());
        out[6..8].copy_from_slice(&self.entity_count.to_le_bytes());
        out[8..10].copy_from_slice(&self.light_count.to_le_bytes());
        out[10..12].copy_from_slice(&self.flags.to_le_bytes());
        out[12] = self.clear_color.r;
        out[13] = self.clear_color.g;
        out[14] = self.clear_color.b;
        out[15] = self.clear_color.a;
        out[16..20].copy_from_slice(&self.ambient_rgb[0].to_le_bytes());
        out[20..24].copy_from_slice(&self.ambient_rgb[1].to_le_bytes());
        out[24..28].copy_from_slice(&self.ambient_rgb[2].to_le_bytes());
        out[28..32].copy_from_slice(&self.reserved.to_le_bytes());
        out
    }

    pub fn from_le_bytes(bytes: &[u8]) -> Result<Self, FormatError> {
        if bytes.len() < Self::SIZE {
            return Err(FormatError::BufferTooShort {
                expected: Self::SIZE,
                found: bytes.len(),
            });
        }
        let magic: [u8; 4] = bytes[0..4].try_into().unwrap();
        if magic != MAGIC_PS2SCENE {
            return Err(FormatError::InvalidMagic);
        }
        let version = u16::from_le_bytes(bytes[4..6].try_into().unwrap());
        if version != FORMAT_VERSION {
            return Err(FormatError::UnsupportedVersion {
                found: version,
                expected: FORMAT_VERSION,
            });
        }
        Ok(Self {
            magic,
            version,
            entity_count: u16::from_le_bytes(bytes[6..8].try_into().unwrap()),
            light_count: u16::from_le_bytes(bytes[8..10].try_into().unwrap()),
            flags: u16::from_le_bytes(bytes[10..12].try_into().unwrap()),
            clear_color: Rgba32::new(bytes[12], bytes[13], bytes[14], bytes[15]),
            ambient_rgb: [
                f32::from_le_bytes(bytes[16..20].try_into().unwrap()),
                f32::from_le_bytes(bytes[20..24].try_into().unwrap()),
                f32::from_le_bytes(bytes[24..28].try_into().unwrap()),
            ],
            reserved: u32::from_le_bytes(bytes[28..32].try_into().unwrap()),
        })
    }
}

/// Packs entity visibility (`bit 0`) and 3-bit render/collision layer (`bits 8..10`, `0..=7`)
/// into `Ps2SceneEntity::flags`, backwards compatible with legacy `flags == 1`.
#[inline]
pub const fn encode_entity_flags(visible: bool, layer: u8) -> u32 {
    (visible as u32) | (((layer as u32) & 0x07) << 8)
}

/// Unpacks `(visible, layer)` from `Ps2SceneEntity::flags`.
#[inline]
pub const fn decode_entity_flags(flags: u32) -> (bool, u8) {
    ((flags & 1) != 0, ((flags >> 8) & 0x07) as u8)
}

/// 64-byte (4-qword) 16-byte aligned binary entity record stored in `.ps2scene`.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ps2SceneEntity {
    pub id: u32,
    pub flags: u32,
    pub mesh_hash: u64,
    pub tex_hash: u64,
    pub tint: Rgba32,
    pub pad0: u32,
    pub position: [f32; 3],
    pub rot_x: f32,
    pub rot_y: f32,
    pub rot_z: f32,
    pub scale_uniform: f32,
    pub bounding_radius: f32,
}

impl Ps2SceneEntity {
    pub const SIZE: usize = 64;

    pub fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[0..4].copy_from_slice(&self.id.to_le_bytes());
        out[4..8].copy_from_slice(&self.flags.to_le_bytes());
        out[8..16].copy_from_slice(&self.mesh_hash.to_le_bytes());
        out[16..24].copy_from_slice(&self.tex_hash.to_le_bytes());
        out[24] = self.tint.r;
        out[25] = self.tint.g;
        out[26] = self.tint.b;
        out[27] = self.tint.a;
        out[28..32].copy_from_slice(&self.pad0.to_le_bytes());
        out[32..36].copy_from_slice(&self.position[0].to_le_bytes());
        out[36..40].copy_from_slice(&self.position[1].to_le_bytes());
        out[40..44].copy_from_slice(&self.position[2].to_le_bytes());
        out[44..48].copy_from_slice(&self.rot_x.to_le_bytes());
        out[48..52].copy_from_slice(&self.rot_y.to_le_bytes());
        out[52..56].copy_from_slice(&self.rot_z.to_le_bytes());
        out[56..60].copy_from_slice(&self.scale_uniform.to_le_bytes());
        out[60..64].copy_from_slice(&self.bounding_radius.to_le_bytes());
        out
    }

    pub fn from_le_bytes(bytes: &[u8]) -> Result<Self, FormatError> {
        if bytes.len() < Self::SIZE {
            return Err(FormatError::BufferTooShort {
                expected: Self::SIZE,
                found: bytes.len(),
            });
        }
        Ok(Self {
            id: u32::from_le_bytes(bytes[0..4].try_into().unwrap()),
            flags: u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
            mesh_hash: u64::from_le_bytes(bytes[8..16].try_into().unwrap()),
            tex_hash: u64::from_le_bytes(bytes[16..24].try_into().unwrap()),
            tint: Rgba32::new(bytes[24], bytes[25], bytes[26], bytes[27]),
            pad0: u32::from_le_bytes(bytes[28..32].try_into().unwrap()),
            position: [
                f32::from_le_bytes(bytes[32..36].try_into().unwrap()),
                f32::from_le_bytes(bytes[36..40].try_into().unwrap()),
                f32::from_le_bytes(bytes[40..44].try_into().unwrap()),
            ],
            rot_x: f32::from_le_bytes(bytes[44..48].try_into().unwrap()),
            rot_y: f32::from_le_bytes(bytes[48..52].try_into().unwrap()),
            rot_z: f32::from_le_bytes(bytes[52..56].try_into().unwrap()),
            scale_uniform: f32::from_le_bytes(bytes[56..60].try_into().unwrap()),
            bounding_radius: f32::from_le_bytes(bytes[60..64].try_into().unwrap()),
        })
    }
}

/// 32-byte (2-qword) 16-byte aligned directional light record in `.ps2scene`.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ps2SceneLight {
    pub direction: [f32; 3],
    pub intensity: f32,
    pub color: Rgba32,
    pub reserved: [u32; 3],
}

impl Ps2SceneLight {
    pub const SIZE: usize = 32;

    pub const fn new(direction: [f32; 3], intensity: f32, color: Rgba32) -> Self {
        Self {
            direction,
            intensity,
            color,
            reserved: [0; 3],
        }
    }

    pub fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[0..4].copy_from_slice(&self.direction[0].to_le_bytes());
        out[4..8].copy_from_slice(&self.direction[1].to_le_bytes());
        out[8..12].copy_from_slice(&self.direction[2].to_le_bytes());
        out[12..16].copy_from_slice(&self.intensity.to_le_bytes());
        out[16] = self.color.r;
        out[17] = self.color.g;
        out[18] = self.color.b;
        out[19] = self.color.a;
        out[20..24].copy_from_slice(&self.reserved[0].to_le_bytes());
        out[24..28].copy_from_slice(&self.reserved[1].to_le_bytes());
        out[28..32].copy_from_slice(&self.reserved[2].to_le_bytes());
        out
    }

    pub fn from_le_bytes(bytes: &[u8]) -> Result<Self, FormatError> {
        if bytes.len() < Self::SIZE {
            return Err(FormatError::BufferTooShort {
                expected: Self::SIZE,
                found: bytes.len(),
            });
        }
        Ok(Self {
            direction: [
                f32::from_le_bytes(bytes[0..4].try_into().unwrap()),
                f32::from_le_bytes(bytes[4..8].try_into().unwrap()),
                f32::from_le_bytes(bytes[8..12].try_into().unwrap()),
            ],
            intensity: f32::from_le_bytes(bytes[12..16].try_into().unwrap()),
            color: Rgba32::new(bytes[16], bytes[17], bytes[18], bytes[19]),
            reserved: [
                u32::from_le_bytes(bytes[20..24].try_into().unwrap()),
                u32::from_le_bytes(bytes[24..28].try_into().unwrap()),
                u32::from_le_bytes(bytes[28..32].try_into().unwrap()),
            ],
        })
    }
}
