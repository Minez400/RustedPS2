//! Unit cube geometry (6 faces, 12 triangles) and procedural 64x64 PSMT8 texture + 256-color CLUT.

use ps2_formats::{Align16, Rgba32};
use ps2_gs::swizzle::swizzle_psmt8_to_psmct32;
use ps2_vu::math::Vec4;

pub const TEX_SIZE: usize = 64;

#[derive(Clone, Copy)]
pub struct CubeFace {
    pub verts: [[f32; 3]; 4],
    pub normal: [f32; 3],
    pub tint: [u8; 3],
}

pub const CUBE_FACES: [CubeFace; 6] = [
    // Front (+Z)
    CubeFace {
        verts: [
            [-1.0, -1.0, 1.0],
            [1.0, -1.0, 1.0],
            [1.0, 1.0, 1.0],
            [-1.0, 1.0, 1.0],
        ],
        normal: [0.0, 0.0, 1.0],
        tint: [0x80, 0x70, 0x60],
    },
    // Back (-Z)
    CubeFace {
        verts: [
            [1.0, -1.0, -1.0],
            [-1.0, -1.0, -1.0],
            [-1.0, 1.0, -1.0],
            [1.0, 1.0, -1.0],
        ],
        normal: [0.0, 0.0, -1.0],
        tint: [0x60, 0x80, 0x70],
    },
    // Right (+X)
    CubeFace {
        verts: [
            [1.0, -1.0, 1.0],
            [1.0, -1.0, -1.0],
            [1.0, 1.0, -1.0],
            [1.0, 1.0, 1.0],
        ],
        normal: [1.0, 0.0, 0.0],
        tint: [0x60, 0x70, 0x80],
    },
    // Left (-X)
    CubeFace {
        verts: [
            [-1.0, -1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [-1.0, 1.0, 1.0],
            [-1.0, 1.0, -1.0],
        ],
        normal: [-1.0, 0.0, 0.0],
        tint: [0x80, 0x60, 0x78],
    },
    // Top (+Y)
    CubeFace {
        verts: [
            [-1.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
            [1.0, 1.0, -1.0],
            [-1.0, 1.0, -1.0],
        ],
        normal: [0.0, 1.0, 0.0],
        tint: [0x78, 0x80, 0x60],
    },
    // Bottom (-Y)
    CubeFace {
        verts: [
            [-1.0, -1.0, -1.0],
            [1.0, -1.0, -1.0],
            [1.0, -1.0, 1.0],
            [-1.0, -1.0, 1.0],
        ],
        normal: [0.0, -1.0, 0.0],
        tint: [0x68, 0x68, 0x80],
    },
];

pub const QUAD_UVS: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];

/// Builds a 16-byte aligned 64x64 PSMT8 checkerboard texture (pre-swizzled to PSMCT32)
/// and its 256-entry RGBA32 CLUT palette.
pub fn generate_swizzled_checkerboard(
    swizzled_out: &mut Align16<[u8; TEX_SIZE * TEX_SIZE]>,
    clut_out: &mut Align16<[u32; 256]>,
) {
    let mut linear = [0u8; TEX_SIZE * TEX_SIZE];
    let mut y = 0usize;
    while y < TEX_SIZE {
        let mut x = 0usize;
        while x < TEX_SIZE {
            let border = x < 2 || y < 2 || x >= TEX_SIZE - 2 || y >= TEX_SIZE - 2;
            let checker = ((x >> 3) ^ (y >> 3)) & 1;
            linear[y * TEX_SIZE + x] = if border {
                2
            } else if checker == 0 {
                0
            } else {
                1
            };
            x += 1;
        }
        y += 1;
    }

    let _ = swizzle_psmt8_to_psmct32(&linear, swizzled_out.get_mut(), TEX_SIZE, TEX_SIZE);

    let palette = clut_out.get_mut();
    let pack = |c: Rgba32| {
        (c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16) | ((c.a as u32) << 24)
    };
    palette[0] = pack(Rgba32::new(235, 240, 250, 0x80));
    palette[1] = pack(Rgba32::new(56, 118, 210, 0x80));
    palette[2] = pack(Rgba32::new(245, 166, 35, 0x80));
}

#[inline]
pub fn face_normal_vec4(n: [f32; 3]) -> Vec4 {
    Vec4::dir(n[0], n[1], n[2])
}
