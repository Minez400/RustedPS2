//! Quantized 16-byte aligned PS2 VU1 vertex and chunk descriptors shared between PC cooker and PS2 runtime.

use crate::header::FormatError;

/// Compact 16-byte (1 quadword) quantized vertex ready for `VIF1 UNPACK` into VU1 Data Memory.
///
/// Layout (16 bytes total):
/// - `pos: [i16; 3]` (6 bytes): quantized position in fixed-point `[-32767, 32767]`
/// - `flags: u16` (2 bytes): bit 0 = GS `ADC` skip-kick flag (triangle strip restart without degenerate tris)
/// - `uv: [i16; 2]` (4 bytes): quantized UV (`12.4` or normalized `i16`)
/// - `normal: [i8; 3]` (3 bytes): signed unit normal `[-127, 127]`
/// - `material_slot: u8` (1 byte): sub-material / weight index
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ps2VertexPacked {
    pub pos: [i16; 3],
    pub flags: u16,
    pub uv: [i16; 2],
    pub normal: [i8; 3],
    pub material_slot: u8,
}

impl Ps2VertexPacked {
    pub const SIZE: usize = 16;
    pub const FLAG_ADC_SKIP: u16 = 1 << 0;

    #[inline]
    pub const fn new(pos: [i16; 3], normal: [i8; 3], uv: [i16; 2], adc_skip: bool) -> Self {
        Self {
            pos,
            flags: if adc_skip { Self::FLAG_ADC_SKIP } else { 0 },
            uv,
            normal,
            material_slot: 0,
        }
    }

    #[inline]
    pub const fn is_adc_skip(self) -> bool {
        (self.flags & Self::FLAG_ADC_SKIP) != 0
    }

    pub fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[0..2].copy_from_slice(&self.pos[0].to_le_bytes());
        out[2..4].copy_from_slice(&self.pos[1].to_le_bytes());
        out[4..6].copy_from_slice(&self.pos[2].to_le_bytes());
        out[6..8].copy_from_slice(&self.flags.to_le_bytes());
        out[8..10].copy_from_slice(&self.uv[0].to_le_bytes());
        out[10..12].copy_from_slice(&self.uv[1].to_le_bytes());
        out[12] = self.normal[0] as u8;
        out[13] = self.normal[1] as u8;
        out[14] = self.normal[2] as u8;
        out[15] = self.material_slot;
        out
    }

    pub fn from_le_bytes(buf: &[u8]) -> Result<Self, FormatError> {
        if buf.len() < Self::SIZE {
            return Err(FormatError::BufferTooShort {
                expected: Self::SIZE,
                found: buf.len(),
            });
        }
        Ok(Self {
            pos: [
                i16::from_le_bytes([buf[0], buf[1]]),
                i16::from_le_bytes([buf[2], buf[3]]),
                i16::from_le_bytes([buf[4], buf[5]]),
            ],
            flags: u16::from_le_bytes([buf[6], buf[7]]),
            uv: [
                i16::from_le_bytes([buf[8], buf[9]]),
                i16::from_le_bytes([buf[10], buf[11]]),
            ],
            normal: [buf[12] as i8, buf[13] as i8, buf[14] as i8],
            material_slot: buf[15],
        })
    }
}

/// 32-byte (2 quadwords) VU1 draw-batch descriptor with precomputed bounding sphere for EE frustum culling.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ps2VuChunkDesc {
    pub vertex_offset: u32,
    pub vertex_count: u32,
    pub material_index: u32,
    pub flags: u32,
    /// `[center_x, center_y, center_z, radius]` in model space.
    pub bounding_sphere: [f32; 4],
}

impl Ps2VuChunkDesc {
    pub const SIZE: usize = 32;

    #[inline]
    pub const fn new(
        vertex_offset: u32,
        vertex_count: u32,
        material_index: u32,
        bounding_sphere: [f32; 4],
    ) -> Self {
        Self {
            vertex_offset,
            vertex_count,
            material_index,
            flags: 0,
            bounding_sphere,
        }
    }

    pub fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[0..4].copy_from_slice(&self.vertex_offset.to_le_bytes());
        out[4..8].copy_from_slice(&self.vertex_count.to_le_bytes());
        out[8..12].copy_from_slice(&self.material_index.to_le_bytes());
        out[12..16].copy_from_slice(&self.flags.to_le_bytes());
        for (i, val) in self.bounding_sphere.iter().enumerate() {
            let base = 16 + i * 4;
            out[base..base + 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }

    pub fn from_le_bytes(buf: &[u8]) -> Result<Self, FormatError> {
        if buf.len() < Self::SIZE {
            return Err(FormatError::BufferTooShort {
                expected: Self::SIZE,
                found: buf.len(),
            });
        }
        let rd_u32 = |o: usize| u32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]);
        let rd_f32 = |o: usize| f32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]);
        Ok(Self {
            vertex_offset: rd_u32(0),
            vertex_count: rd_u32(4),
            material_index: rd_u32(8),
            flags: rd_u32(12),
            bounding_sphere: [rd_f32(16), rd_f32(20), rd_f32(24), rd_f32(28)],
        })
    }
}
