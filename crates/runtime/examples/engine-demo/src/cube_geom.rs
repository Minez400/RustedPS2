//! Procedural textured cube geometry and swizzled `PSMT8` tile texture for `engine-demo`.

use ps2_formats::Align16;
use ps2_gs::swizzle::swizzle_psmt8_to_psmct32;
use ps2_vu::math::Vec4;

pub const CUBE_TEX_SIZE: usize = 64;

#[derive(Clone, Copy)]
pub struct CubeFace {
    pub verts: [[f32; 3]; 4],
    pub normal: [f32; 3],
}

pub const QUAD_UVS: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

pub const CUBE_FACES: [CubeFace; 6] = [
    CubeFace {
        verts: [[-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]],
        normal: [0.0, 0.0, 1.0],
    },
    CubeFace {
        verts: [[1.0, -1.0, -1.0], [-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [1.0, 1.0, -1.0]],
        normal: [0.0, 0.0, -1.0],
    },
    CubeFace {
        verts: [[1.0, -1.0, 1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0]],
        normal: [1.0, 0.0, 0.0],
    },
    CubeFace {
        verts: [[-1.0, -1.0, -1.0], [-1.0, -1.0, 1.0], [-1.0, 1.0, 1.0], [-1.0, 1.0, -1.0]],
        normal: [-1.0, 0.0, 0.0],
    },
    CubeFace {
        verts: [[-1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0]],
        normal: [0.0, 1.0, 0.0],
    },
    CubeFace {
        verts: [[-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, 1.0]],
        normal: [0.0, -1.0, 0.0],
    },
];

#[inline]
pub fn face_normal_vec4(n: [f32; 3]) -> Vec4 {
    Vec4::dir(n[0], n[1], n[2])
}

/// Generates a crisp 64x64 `PSMT8` tech-grid texture, swizzled for 32x32 `PSMCT32` upload.
pub fn generate_tech_tile(
    out_swizzled: &mut Align16<[u8; CUBE_TEX_SIZE * CUBE_TEX_SIZE]>,
    out_clut: &mut Align16<[u32; 256]>,
) {
    let mut linear = [0u8; CUBE_TEX_SIZE * CUBE_TEX_SIZE];
    let mut y = 0;
    while y < CUBE_TEX_SIZE {
        let mut x = 0;
        while x < CUBE_TEX_SIZE {
            let border = x < 3 || y < 3 || x >= CUBE_TEX_SIZE - 3 || y >= CUBE_TEX_SIZE - 3;
            let checker = ((x / 8) + (y / 8)) & 1;
            linear[y * CUBE_TEX_SIZE + x] = if border {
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
    swizzle_psmt8_to_psmct32(&linear, out_swizzled.get_mut(), CUBE_TEX_SIZE, CUBE_TEX_SIZE);

    let clut = out_clut.get_mut();
    let mut i = 0;
    while i < 256 {
        clut[i] = 0x80FF_FFFF;
        i += 1;
    }
    clut[0] = 0x80E8_DCD4; // warm light tile
    clut[1] = 0x80B0_6C30; // deep PS2 slate-blue tile
    clut[2] = 0x8040_B8FF; // crisp cyan-amber highlight border
}
