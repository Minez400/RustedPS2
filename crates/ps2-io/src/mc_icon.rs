//! PlayStation 2 OSDSYS `icon.sys` (`964` bytes) and 3D `.ico`/`.icn` save icon encoders (`#![no_std]`).
//!
//! Layout verified directly against `ps2dev/ps2sdk` (`mcIcon` in `ee/rpc/memorycard/include/libmc.h`,
//! `ee/libcglue/src/sjis.c`) and `ps2_ps2icon.hpp` / `ps2_ps2icon.cpp`.

use core::convert::TryInto;

pub const ICON_SYS_SIZE: usize = 964;
pub const ICON_MAGIC_ICO: u32 = 0x0001_0000;
pub const ICON_ICO_RESERVED: u32 = 0x3F80_0000;
pub const ICON_TEX_UNCOMPRESSED: u32 = 0x07;
pub const ICON_TEX_SIZE: usize = 128;

#[repr(u16)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McIconType {
    SavedData = 0,
    SoftwarePs2 = 1,
    SoftwarePocket = 2,
    SettingsData = 3,
    SystemDriver = 4,
}

impl McIconType {
    pub const fn from_raw(v: u16) -> Self {
        match v {
            1 => Self::SoftwarePs2,
            2 => Self::SoftwarePocket,
            3 => Self::SettingsData,
            4 => Self::SystemDriver,
            _ => Self::SavedData,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McIconError {
    InvalidHeader,
    BufferTooSmall,
    InvalidVertexCount,
}

const SJIS_SPECIAL: &[(u8, u16)] = &[
    (b' ', 0x4081),
    (b'[', 0x6D81),
    (b']', 0x6E81),
    (b'-', 0x7C81),
    (b'.', 0x4481),
    (b'+', 0x7B81),
    (b'*', 0x9681),
    (b'/', 0x5E81),
    (b'!', 0x4981),
    (b'"', 0x6881),
    (b'#', 0x9481),
    (b'$', 0x9081),
    (b'%', 0x9381),
    (b'&', 0x9581),
    (b'\'', 0x6681),
    (b'(', 0x6981),
    (b')', 0x6A81),
    (b'=', 0x8181),
    (b'|', 0x6281),
    (b'\\', 0x8F81),
    (b'?', 0x4881),
    (b'_', 0x5181),
    (b'{', 0x6F81),
    (b'}', 0x7081),
    (b'@', 0x9781),
    (b';', 0x4781),
    (b':', 0x4681),
    (b'<', 0x8381),
    (b'>', 0x8481),
    (b'`', 0x4D81),
];

/// Encodes an ASCII string into OSDSYS Shift-JIS `u16` glyphs (from `ps2sdk/ee/libcglue/src/sjis.c`),
/// returning the number of Shift-JIS glyphs written (up to `32`, ignoring `\n`).
pub fn ascii_to_sjis_title(ascii: &str, out: &mut [u16; 34]) -> usize {
    out.fill(0);
    let mut n = 0usize;
    for &b in ascii.as_bytes() {
        if b == b'\n' || b == b'\r' {
            continue;
        }
        if n >= 32 {
            break;
        }
        let code = if let Some(&(_, sj)) = SJIS_SPECIAL.iter().find(|&&(ch, _)| ch == b) {
            sj
        } else if b.is_ascii_digit() || b.is_ascii_uppercase() {
            ((u16::from(b) + 0x1F) << 8) | 0x82
        } else if b.is_ascii_lowercase() {
            ((u16::from(b) + 0x20) << 8) | 0x82
        } else {
            0x4081
        };
        out[n] = code;
        n += 1;
    }
    n
}

fn copy_name64(name: &str) -> [u8; 64] {
    let mut out = [0u8; 64];
    let n = name.len().min(63);
    out[..n].copy_from_slice(&name.as_bytes()[..n]);
    out
}

/// Complete `964`-byte `mcIcon` configuration struct for OSDSYS `icon.sys`.
#[derive(Clone, Copy, Debug)]
pub struct McIconSys {
    pub icon_type: McIconType,
    pub nl_offset: u16,
    pub trans: u32,
    pub bg_col: [[i32; 4]; 4],
    pub light_dir: [[f32; 4]; 3],
    pub light_col: [[f32; 4]; 3],
    pub light_ambient: [f32; 4],
    pub title: [u16; 34],
    pub view: [u8; 64],
    pub copy: [u8; 64],
    pub del: [u8; 64],
}

impl McIconSys {
    pub fn new(title_text: &str, icon_filename: &str) -> Self {
        let mut title = [0u16; 34];
        ascii_to_sjis_title(title_text, &mut title);
        let nl_offset = if title_text.contains('\n') {
            let before_nl = title_text
                .bytes()
                .take_while(|&b| b != b'\n')
                .filter(|&b| b != b'\r')
                .count();
            (before_nl.min(32) * 2) as u16
        } else {
            0
        };
        let name = copy_name64(icon_filename);
        Self {
            icon_type: McIconType::SavedData,
            nl_offset,
            trans: 0x60,
            bg_col: [
                [32, 48, 96, 0],
                [64, 96, 160, 0],
                [24, 32, 64, 0],
                [32, 48, 96, 0],
            ],
            light_dir: [
                [0.5, 0.5, 0.5, 0.0],
                [0.0, -0.4, -0.1, 0.0],
                [-0.5, -0.5, 0.5, 0.0],
            ],
            light_col: [
                [0.4, 0.4, 0.4, 0.0],
                [0.4, 0.4, 0.4, 0.0],
                [0.5, 0.5, 0.5, 0.0],
            ],
            light_ambient: [0.5, 0.5, 0.5, 0.0],
            title,
            view: name,
            copy: name,
            del: name,
        }
    }

    pub fn view_name(&self) -> &str {
        let len = self.view.iter().position(|&b| b == 0).unwrap_or(64);
        core::str::from_utf8(&self.view[..len]).unwrap_or("")
    }

    pub fn to_bytes(&self) -> [u8; ICON_SYS_SIZE] {
        let mut out = [0u8; ICON_SYS_SIZE];
        out[0..4].copy_from_slice(b"PS2D");
        out[4..6].copy_from_slice(&(self.icon_type as u16).to_le_bytes());
        out[6..8].copy_from_slice(&self.nl_offset.to_le_bytes());
        out[12..16].copy_from_slice(&self.trans.clamp(0, 0x80).to_le_bytes());

        let mut cur = 16usize;
        for corner in &self.bg_col {
            for &c in corner {
                out[cur..cur + 4].copy_from_slice(&c.to_le_bytes());
                cur += 4;
            }
        }
        for dir in &self.light_dir {
            for &f in dir {
                out[cur..cur + 4].copy_from_slice(&f.clamp(-9.0, 9.0).to_le_bytes());
                cur += 4;
            }
        }
        for col in &self.light_col {
            for &f in col {
                out[cur..cur + 4].copy_from_slice(&f.clamp(0.0, 2.0).to_le_bytes());
                cur += 4;
            }
        }
        for &f in &self.light_ambient {
            out[cur..cur + 4].copy_from_slice(&f.clamp(0.0, 2.0).to_le_bytes());
            cur += 4;
        }
        for &w in &self.title {
            out[cur..cur + 2].copy_from_slice(&w.to_le_bytes());
            cur += 2;
        }
        out[cur..cur + 64].copy_from_slice(&self.view);
        cur += 64;
        out[cur..cur + 64].copy_from_slice(&self.copy);
        cur += 64;
        out[cur..cur + 64].copy_from_slice(&self.del);
        out
    }

    pub fn from_bytes(raw: &[u8]) -> Result<Self, McIconError> {
        if raw.len() < ICON_SYS_SIZE || &raw[0..4] != b"PS2D" {
            return Err(McIconError::InvalidHeader);
        }
        let read_i32 = |off: usize| i32::from_le_bytes(raw[off..off + 4].try_into().unwrap());
        let read_f32 = |off: usize| f32::from_le_bytes(raw[off..off + 4].try_into().unwrap());

        let mut bg_col = [[0i32; 4]; 4];
        let mut cur = 16usize;
        for row in &mut bg_col {
            for v in row.iter_mut() {
                *v = read_i32(cur);
                cur += 4;
            }
        }
        let mut light_dir = [[0.0f32; 4]; 3];
        for row in &mut light_dir {
            for v in row.iter_mut() {
                *v = read_f32(cur);
                cur += 4;
            }
        }
        let mut light_col = [[0.0f32; 4]; 3];
        for row in &mut light_col {
            for v in row.iter_mut() {
                *v = read_f32(cur);
                cur += 4;
            }
        }
        let mut light_ambient = [0.0f32; 4];
        for v in &mut light_ambient {
            *v = read_f32(cur);
            cur += 4;
        }
        let mut title = [0u16; 34];
        for w in &mut title {
            *w = u16::from_le_bytes(raw[cur..cur + 2].try_into().unwrap());
            cur += 2;
        }
        let mut view = [0u8; 64];
        let mut copy = [0u8; 64];
        let mut del = [0u8; 64];
        view.copy_from_slice(&raw[cur..cur + 64]);
        copy.copy_from_slice(&raw[cur + 64..cur + 128]);
        del.copy_from_slice(&raw[cur + 128..cur + 192]);

        Ok(Self {
            icon_type: McIconType::from_raw(u16::from_le_bytes(raw[4..6].try_into().unwrap())),
            nl_offset: u16::from_le_bytes(raw[6..8].try_into().unwrap()),
            trans: u32::from_le_bytes(raw[12..16].try_into().unwrap()),
            bg_col,
            light_dir,
            light_col,
            light_ambient,
            title,
            view,
            copy,
            del,
        })
    }
}

#[inline]
fn f32_to_ico_f16(v: f32) -> i16 {
    (v * 4096.0).clamp(-32767.0, 32767.0) as i16
}

#[inline]
fn pack_a1b5g5r5(rgba: [u8; 4]) -> u16 {
    let r = u16::from(rgba[0] >> 3) & 0x1F;
    let g = (u16::from(rgba[1] >> 3) & 0x1F) << 5;
    let b = (u16::from(rgba[2] >> 3) & 0x1F) << 10;
    let a = if rgba[3] >= 128 { 0x8000 } else { 0 };
    r | g | b | a
}

/// Encodes a static uncompressed PS2 3D `.ico` file (`header + vertex segment + anim_header + 128x128 A1B5G5R5`).
pub fn write_static_icon(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    colors: &[[u8; 4]],
    tex_rgba_128x128: Option<&[u8]>,
    fallback_tex_rgba: [u8; 4],
    out: &mut [u8],
) -> Result<usize, McIconError> {
    let n = positions.len();
    if n == 0 || !n.is_multiple_of(3) || normals.len() != n || uvs.len() != n || colors.len() != n {
        return Err(McIconError::InvalidVertexCount);
    }
    let tex_bytes = ICON_TEX_SIZE * ICON_TEX_SIZE * 2;
    let total = 20 + n * 24 + 20 + tex_bytes;
    if out.len() < total {
        return Err(McIconError::BufferTooSmall);
    }

    let mut cur = 0usize;
    let mut push_u32 = |v: u32| {
        out[cur..cur + 4].copy_from_slice(&v.to_le_bytes());
        cur += 4;
    };
    push_u32(ICON_MAGIC_ICO);
    push_u32(1); // animation_shapes
    push_u32(ICON_TEX_UNCOMPRESSED);
    push_u32(ICON_ICO_RESERVED);
    push_u32(n as u32);

    for i in 0..n {
        for &c in &positions[i] {
            out[cur..cur + 2].copy_from_slice(&f32_to_ico_f16(c).to_le_bytes());
            cur += 2;
        }
        out[cur..cur + 2].copy_from_slice(&0i16.to_le_bytes());
        cur += 2;

        for &c in &normals[i] {
            out[cur..cur + 2].copy_from_slice(&f32_to_ico_f16(c).to_le_bytes());
            cur += 2;
        }
        out[cur..cur + 2].copy_from_slice(&0i16.to_le_bytes());
        cur += 2;

        out[cur..cur + 2].copy_from_slice(&f32_to_ico_f16(uvs[i][0]).to_le_bytes());
        out[cur + 2..cur + 4].copy_from_slice(&f32_to_ico_f16(uvs[i][1]).to_le_bytes());
        out[cur + 4..cur + 8].copy_from_slice(&colors[i]);
        cur += 8;
    }

    // Animation header (`20` bytes) with `n_frames = 0`.
    out[cur..cur + 4].copy_from_slice(&1u32.to_le_bytes());
    out[cur + 4..cur + 8].copy_from_slice(&1u32.to_le_bytes());
    out[cur + 8..cur + 12].copy_from_slice(&1.0f32.to_le_bytes());
    out[cur + 12..cur + 20].fill(0);
    cur += 20;

    let solid_px = pack_a1b5g5r5(fallback_tex_rgba);
    for px in 0..(ICON_TEX_SIZE * ICON_TEX_SIZE) {
        let p = match tex_rgba_128x128 {
            Some(buf) if (px + 1) * 4 <= buf.len() => {
                pack_a1b5g5r5([buf[px * 4], buf[px * 4 + 1], buf[px * 4 + 2], buf[px * 4 + 3]])
            }
            _ => solid_px,
        };
        out[cur..cur + 2].copy_from_slice(&p.to_le_bytes());
        cur += 2;
    }

    Ok(cur)
}

/// Generates a 12-triangle (`36`-vertex) 3D PS2 `.ico` cube directly ready for OSDSYS.
pub fn write_cube_icon(
    rgba_color: [u8; 4],
    tex_rgba_128x128: Option<&[u8]>,
    out: &mut [u8],
) -> Result<usize, McIconError> {
    const FACES: [([[f32; 3]; 4], [f32; 3]); 6] = [
        ([[-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]], [0.0, 0.0, 1.0]),
        ([[1.0, -1.0, -1.0], [-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [1.0, 1.0, -1.0]], [0.0, 0.0, -1.0]),
        ([[1.0, -1.0, 1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0]], [1.0, 0.0, 0.0]),
        ([[-1.0, -1.0, -1.0], [-1.0, -1.0, 1.0], [-1.0, 1.0, 1.0], [-1.0, 1.0, -1.0]], [-1.0, 0.0, 0.0]),
        ([[-1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0]], [0.0, 1.0, 0.0]),
        ([[-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, 1.0]], [0.0, -1.0, 0.0]),
    ];
    const QUAD_UV: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    const IDX: [usize; 6] = [0, 1, 2, 0, 2, 3];

    let mut pos = [[0.0f32; 3]; 36];
    let mut nrm = [[0.0f32; 3]; 36];
    let mut uvs = [[0.0f32; 2]; 36];
    let colors = [rgba_color; 36];

    let mut k = 0usize;
    for (quad, normal) in FACES {
        for &vi in &IDX {
            pos[k] = [quad[vi][0] * 1.4, quad[vi][1] * 1.4, quad[vi][2] * 1.4];
            nrm[k] = normal;
            uvs[k] = QUAD_UV[vi];
            k += 1;
        }
    }
    write_static_icon(&pos, &nrm, &uvs, &colors, tex_rgba_128x128, rgba_color, out)
}

/// Streams a solid-color 12-triangle (`36`-vertex) 3D PS2 `.ico` cube into `sink` using only a
/// small caller-provided scratch buffer (`chunk_buf.len() >= 1024`), avoiding a 34 KB static buffer.
/// Produces output byte-for-byte identical to [`write_cube_icon`] with `tex_rgba_128x128 = None`.
pub fn stream_cube_icon<E>(
    rgba_color: [u8; 4],
    chunk_buf: &mut [u8],
    mut sink: impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<usize, Result<McIconError, E>> {
    const FACES: [([[f32; 3]; 4], [f32; 3]); 6] = [
        ([[-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]], [0.0, 0.0, 1.0]),
        ([[1.0, -1.0, -1.0], [-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [1.0, 1.0, -1.0]], [0.0, 0.0, -1.0]),
        ([[1.0, -1.0, 1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0]], [1.0, 0.0, 0.0]),
        ([[-1.0, -1.0, -1.0], [-1.0, -1.0, 1.0], [-1.0, 1.0, 1.0], [-1.0, 1.0, -1.0]], [-1.0, 0.0, 0.0]),
        ([[-1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0]], [0.0, 1.0, 0.0]),
        ([[-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, 1.0]], [0.0, -1.0, 0.0]),
    ];
    const QUAD_UV: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    const IDX: [usize; 6] = [0, 1, 2, 0, 2, 3];
    const VERT_COUNT: usize = 36;
    const HDR_BYTES: usize = 20 + VERT_COUNT * 24 + 20;

    if chunk_buf.len() < HDR_BYTES {
        return Err(Ok(McIconError::BufferTooSmall));
    }

    let mut cur = 0usize;
    let mut push_u32 = |v: u32| {
        chunk_buf[cur..cur + 4].copy_from_slice(&v.to_le_bytes());
        cur += 4;
    };
    push_u32(ICON_MAGIC_ICO);
    push_u32(1);
    push_u32(ICON_TEX_UNCOMPRESSED);
    push_u32(ICON_ICO_RESERVED);
    push_u32(VERT_COUNT as u32);

    for (quad, normal) in FACES {
        for &vi in &IDX {
            for c in quad[vi] {
                chunk_buf[cur..cur + 2].copy_from_slice(&f32_to_ico_f16(c * 1.4).to_le_bytes());
                cur += 2;
            }
            chunk_buf[cur..cur + 2].copy_from_slice(&0i16.to_le_bytes());
            cur += 2;

            for c in normal {
                chunk_buf[cur..cur + 2].copy_from_slice(&f32_to_ico_f16(c).to_le_bytes());
                cur += 2;
            }
            chunk_buf[cur..cur + 2].copy_from_slice(&0i16.to_le_bytes());
            cur += 2;

            chunk_buf[cur..cur + 2].copy_from_slice(&f32_to_ico_f16(QUAD_UV[vi][0]).to_le_bytes());
            chunk_buf[cur + 2..cur + 4]
                .copy_from_slice(&f32_to_ico_f16(QUAD_UV[vi][1]).to_le_bytes());
            chunk_buf[cur + 4..cur + 8].copy_from_slice(&rgba_color);
            cur += 8;
        }
    }

    chunk_buf[cur..cur + 4].copy_from_slice(&1u32.to_le_bytes());
    chunk_buf[cur + 4..cur + 8].copy_from_slice(&1u32.to_le_bytes());
    chunk_buf[cur + 8..cur + 12].copy_from_slice(&1.0f32.to_le_bytes());
    chunk_buf[cur + 12..cur + 20].fill(0);
    cur += 20;

    sink(&chunk_buf[..cur]).map_err(Err)?;

    let solid_px = pack_a1b5g5r5(rgba_color).to_le_bytes();
    let tex_bytes = ICON_TEX_SIZE * ICON_TEX_SIZE * 2;
    let fill_len = (chunk_buf.len() & !1).min(tex_bytes);
    for pair in chunk_buf[..fill_len].as_chunks_mut::<2>().0 {
        *pair = solid_px;
    }
    let mut rem = tex_bytes;
    while rem > 0 {
        let take = rem.min(fill_len);
        sink(&chunk_buf[..take]).map_err(Err)?;
        rem -= take;
    }

    Ok(cur + tex_bytes)
}
