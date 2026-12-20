//! Offline PS2 3D mesh cooker (`.gltf`/`.glb` -> `.ps2mesh`):
//! Pure-Rust triangle stripifier with GS `ADC` restart flags, VU1 double-buffer chunking
//! (`<= 72` vertices/chunk), per-chunk bounding spheres, and `i16`/`i8` VIF UNPACK quantization.

use std::collections::HashMap;
use std::path::Path;

use ps2_formats::{Ps2MeshHeader, Ps2VertexPacked, Ps2VuChunkDesc};

/// Conservative batch limit fitting inside VU1's 16 KB double-buffered Data Memory (1024 qwords).
pub const MAX_VU1_CHUNK_VERTS: usize = 72;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

#[derive(Clone, Debug)]
pub struct RawMeshInput {
    pub vertices: Vec<RawVertex>,
    pub indices: Vec<u32>,
}

/// Output element of the GS-ADC triangle stripifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StripVertex {
    pub index: u32,
    /// When `true`, GS `ADC` bit suppresses primitive kick (starts a new strip without degenerate tris).
    pub adc_skip: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CookedMesh {
    pub header: Ps2MeshHeader,
    pub pos_scale: f32,
    pub chunks: Vec<Ps2VuChunkDesc>,
    pub vertices: Vec<Ps2VertexPacked>,
}

impl CookedMesh {
    /// Serializes to 16-byte aligned `.ps2mesh`:
    /// `[Ps2MeshHeader (32B, reserved[0]=pos_scale bits)] [Ps2VuChunkDesc * M] [Ps2VertexPacked * V]`.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut hdr = self.header;
        hdr.reserved[0] = self.pos_scale.to_bits();
        let total = Ps2MeshHeader::SIZE
            + self.chunks.len() * Ps2VuChunkDesc::SIZE
            + self.vertices.len() * Ps2VertexPacked::SIZE;
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&hdr.to_le_bytes());
        for ch in &self.chunks {
            out.extend_from_slice(&ch.to_le_bytes());
        }
        for v in &self.vertices {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out
    }
}

/// Greedy cache-friendly triangle stripifier emitting native PlayStation 2 GS `ADC` restart flags
/// (zero wasted degenerate triangles, exact 1:1 preservation of all input triangles).
pub fn stripify_with_adc(indices: &[u32]) -> Vec<StripVertex> {
    let tri_count = indices.len() / 3;
    if tri_count == 0 {
        return Vec::new();
    }

    let mut tris: Vec<[u32; 3]> = Vec::with_capacity(tri_count);
    let mut edge_to_tris: HashMap<(u32, u32), Vec<usize>> = HashMap::with_capacity(tri_count * 3);

    for t_idx in 0..tri_count {
        let tri = [indices[t_idx * 3], indices[t_idx * 3 + 1], indices[t_idx * 3 + 2]];
        tris.push(tri);
        for e in 0..3 {
            let a = tri[e];
            let b = tri[(e + 1) % 3];
            edge_to_tris.entry((a, b)).or_default().push(t_idx);
        }
    }

    let mut visited = vec![false; tri_count];
    let mut out = Vec::with_capacity(tri_count * 2);

    for start_t in 0..tri_count {
        if visited[start_t] {
            continue;
        }
        visited[start_t] = true;
        // Rotate starting triangle so edge (b, c) has an unvisited neighbor (c, b) if available.
        let base = tris[start_t];
        let mut rot = base;
        for r in 0..3 {
            let cand_rot = [base[r], base[(r + 1) % 3], base[(r + 2) % 3]];
            let has_neighbor = edge_to_tris
                .get(&(cand_rot[2], cand_rot[1]))
                .is_some_and(|cands| cands.iter().any(|&idx| !visited[idx]));
            if has_neighbor {
                rot = cand_rot;
                break;
            }
        }
        let [a, b, c] = rot;
        out.push(StripVertex { index: a, adc_skip: true });
        out.push(StripVertex { index: b, adc_skip: true });
        out.push(StripVertex { index: c, adc_skip: false });

        let mut prev2 = b;
        let mut prev1 = c;
        let mut next_is_odd = true;

        loop {
            // Even tri (v0,v1,v2) shares reversed edge (v2,v1) with odd tri (v2,v1,v3);
            // Odd tri (v2,v1,v3) shares reversed edge (v2,v3) == (prev2,prev1) with even tri (v2,v3,v4).
            let lookup_edge = if next_is_odd {
                (prev1, prev2)
            } else {
                (prev2, prev1)
            };
            let next_choice = edge_to_tris.get(&lookup_edge).and_then(|candidates| {
                candidates.iter().copied().find(|&cand| !visited[cand])
            });

            let Some(next_t) = next_choice else {
                break;
            };
            visited[next_t] = true;
            let tri = tris[next_t];
            let Some(third) = tri
                .iter()
                .copied()
                .find(|&v| v != lookup_edge.0 && v != lookup_edge.1)
            else {
                break;
            };
            out.push(StripVertex {
                index: third,
                adc_skip: false,
            });
            prev2 = prev1;
            prev1 = third;
            next_is_odd = !next_is_odd;
        }
    }

    out
}

fn quantize_i16(val: f32, inv_scale: f32) -> i16 {
    (val * inv_scale).clamp(-32767.0, 32767.0) as i16
}

fn quantize_i8_normal(val: f32) -> i8 {
    (val * 127.0).clamp(-127.0, 127.0) as i8
}

fn quantize_uv_i16(val: f32) -> i16 {
    // 4.12 fixed-point UV representation (supports tiling up to [-8.0, 8.0))
    (val * 4096.0).clamp(-32767.0, 32767.0) as i16
}

fn compute_bounding_sphere(positions: &[[f32; 3]]) -> [f32; 4] {
    if positions.is_empty() {
        return [0.0; 4];
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for p in positions {
        for axis in 0..3 {
            if p[axis] < min[axis] {
                min[axis] = p[axis];
            }
            if p[axis] > max[axis] {
                max[axis] = p[axis];
            }
        }
    }
    let center = [
        (min[0] + max[0]) * 0.5,
        (min[1] + max[1]) * 0.5,
        (min[2] + max[2]) * 0.5,
    ];
    let mut max_r2 = 0.0f32;
    for p in positions {
        let dx = p[0] - center[0];
        let dy = p[1] - center[1];
        let dz = p[2] - center[2];
        let r2 = dx * dx + dy * dy + dz * dz;
        if r2 > max_r2 {
            max_r2 = r2;
        }
    }
    [center[0], center[1], center[2], max_r2.sqrt().max(1e-4)]
}

/// Cooks raw triangle mesh data into quantized, stripified, VU1-chunked `.ps2mesh`.
pub fn cook_raw_mesh_to_ps2mesh(
    input: &RawMeshInput,
    material_index: u32,
) -> Result<CookedMesh, String> {
    cook_submeshes_to_ps2mesh(&[(material_index, input)])
}

fn cook_submeshes_to_ps2mesh(submeshes: &[(u32, &RawMeshInput)]) -> Result<CookedMesh, String> {
    let any_tris = submeshes
        .iter()
        .any(|(_, inp)| !inp.vertices.is_empty() && inp.indices.len() >= 3);
    if !any_tris {
        return Err("mesh must contain at least one triangle".into());
    }

    let max_abs = submeshes
        .iter()
        .flat_map(|(_, inp)| inp.vertices.iter())
        .flat_map(|v| v.pos.iter().copied())
        .map(f32::abs)
        .fold(1e-4f32, f32::max);
    let pos_scale = max_abs / 32767.0;
    let inv_scale = 32767.0 / max_abs;

    let mut chunks = Vec::new();
    let mut packed_verts = Vec::new();
    let mut max_mat_idx = 0u32;

    for &(material_index, input) in submeshes {
        if input.vertices.is_empty() || input.indices.len() < 3 {
            continue;
        }
        max_mat_idx = max_mat_idx.max(material_index);
        let strip = stripify_with_adc(&input.indices);
        packed_verts.reserve(strip.len() + 16);

        let mut chunk_positions: Vec<[f32; 3]> = Vec::with_capacity(MAX_VU1_CHUNK_VERTS);
        let mut chunk_start = packed_verts.len();
        let mut prev2_idx = 0u32;
        let mut prev1_idx = 0u32;

        let pack_vert = |idx: u32, adc_skip: bool| -> Result<Ps2VertexPacked, String> {
            let rv = input
                .vertices
                .get(idx as usize)
                .ok_or_else(|| format!("vertex index {idx} out of bounds"))?;
            Ok(Ps2VertexPacked::new(
                [
                    quantize_i16(rv.pos[0], inv_scale),
                    quantize_i16(rv.pos[1], inv_scale),
                    quantize_i16(rv.pos[2], inv_scale),
                ],
                [
                    quantize_i8_normal(rv.normal[0]),
                    quantize_i8_normal(rv.normal[1]),
                    quantize_i8_normal(rv.normal[2]),
                ],
                [quantize_uv_i16(rv.uv[0]), quantize_uv_i16(rv.uv[1])],
                adc_skip,
            ))
        };

        let mut strip_parity = false;
        let mut prev_was_restart_first = false;

        for sv in &strip {
            let cur_chunk_len = packed_verts.len() - chunk_start;
            // A strip restart is always 2 consecutive `adc_skip = true` vertices followed by a kick.
            // Only split before the FIRST restart vertex so the pair never straddles a chunk boundary.
            let is_restart_first = sv.adc_skip && !prev_was_restart_first;
            // Never split mid-strip on odd parity (swapping seeds breaks triangle topology on subsequent
            // vertices). Instead split 1 vertex earlier at even parity (`MAX_VU1_CHUNK_VERTS - 1`),
            // or let an odd-parity vertex finish at `MAX_VU1_CHUNK_VERTS` so the next split is even.
            let need_split = cur_chunk_len >= MAX_VU1_CHUNK_VERTS
                || (is_restart_first && cur_chunk_len + 3 > MAX_VU1_CHUNK_VERTS)
                || (!sv.adc_skip && !strip_parity && cur_chunk_len + 1 >= MAX_VU1_CHUNK_VERTS);

            if need_split && cur_chunk_len > 0 {
                chunks.push(Ps2VuChunkDesc::new(
                    chunk_start as u32,
                    cur_chunk_len as u32,
                    material_index,
                    compute_bounding_sphere(&chunk_positions),
                ));
                chunk_start = packed_verts.len();
                chunk_positions.clear();

                // Mid-strip splits always happen at even parity (`!strip_parity`), so re-seeding
                // `(prev2_idx, prev1_idx)` in natural order preserves both winding and connectivity.
                if !sv.adc_skip {
                    packed_verts.push(pack_vert(prev2_idx, true)?);
                    packed_verts.push(pack_vert(prev1_idx, true)?);
                    chunk_positions.push(input.vertices[prev2_idx as usize].pos);
                    chunk_positions.push(input.vertices[prev1_idx as usize].pos);
                    strip_parity = false;
                }
            }

            packed_verts.push(pack_vert(sv.index, sv.adc_skip)?);
            chunk_positions.push(input.vertices[sv.index as usize].pos);
            if sv.adc_skip {
                prev_was_restart_first = !prev_was_restart_first;
                strip_parity = false;
            } else {
                prev_was_restart_first = false;
                strip_parity = !strip_parity;
            }
            prev2_idx = prev1_idx;
            prev1_idx = sv.index;
        }

        let tail_len = packed_verts.len() - chunk_start;
        if tail_len > 0 {
            chunks.push(Ps2VuChunkDesc::new(
                chunk_start as u32,
                tail_len as u32,
                material_index,
                compute_bounding_sphere(&chunk_positions),
            ));
        }
    }

    let mat_count = max_mat_idx.saturating_add(1);
    let mut header = Ps2MeshHeader::new(packed_verts.len() as u32, chunks.len() as u32, mat_count);
    header.reserved[0] = pos_scale.to_bits();

    Ok(CookedMesh {
        header,
        pos_scale,
        chunks,
        vertices: packed_verts,
    })
}

const IDENTITY_4X4: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

fn mul_mat4_col(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] = a[0][r] * b[c][0]
                + a[1][r] * b[c][1]
                + a[2][r] * b[c][2]
                + a[3][r] * b[c][3];
        }
    }
    out
}

fn transform_point(m: [[f32; 4]; 4], p: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * p[0] + m[1][0] * p[1] + m[2][0] * p[2] + m[3][0],
        m[0][1] * p[0] + m[1][1] * p[1] + m[2][1] * p[2] + m[3][1],
        m[0][2] * p[0] + m[1][2] * p[1] + m[2][2] * p[2] + m[3][2],
    ]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normal_matrix_and_det(m: [[f32; 4]; 4]) -> ([[f32; 3]; 3], f32) {
    let c0 = [m[0][0], m[0][1], m[0][2]];
    let c1 = [m[1][0], m[1][1], m[1][2]];
    let c2 = [m[2][0], m[2][1], m[2][2]];
    let n0 = cross3(c1, c2);
    let n1 = cross3(c2, c0);
    let n2 = cross3(c0, c1);
    let det = dot3(c0, n0);
    let sign = if det < 0.0 { -1.0 } else { 1.0 };
    (
        [
            [n0[0] * sign, n0[1] * sign, n0[2] * sign],
            [n1[0] * sign, n1[1] * sign, n1[2] * sign],
            [n2[0] * sign, n2[1] * sign, n2[2] * sign],
        ],
        det,
    )
}

fn transform_normal(nm: [[f32; 3]; 3], n: [f32; 3]) -> [f32; 3] {
    let x = nm[0][0] * n[0] + nm[1][0] * n[1] + nm[2][0] * n[2];
    let y = nm[0][1] * n[0] + nm[1][1] * n[1] + nm[2][1] * n[2];
    let z = nm[0][2] * n[0] + nm[1][2] * n[1] + nm[2][2] * n[2];
    let len = (x * x + y * y + z * z).sqrt();
    if len > 1e-8 && len.is_finite() {
        [x / len, y / len, z / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

fn append_gltf_mesh(
    mesh: gltf::Mesh<'_>,
    world: [[f32; 4]; 4],
    buffers: &[gltf::buffer::Data],
    by_material: &mut std::collections::BTreeMap<u32, RawMeshInput>,
) -> Result<(), String> {
    let (nm, det) = normal_matrix_and_det(world);
    let flip_winding = det < 0.0;

    for prim in mesh.primitives() {
        let reader = prim.reader(|buf| Some(&buffers[buf.index()]));
        let Some(pos_iter) = reader.read_positions() else {
            continue;
        };
        let positions: Vec<[f32; 3]> = pos_iter.collect();
        let normals: Vec<[f32; 3]> = reader
            .read_normals()
            .map(|it| it.collect())
            .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; positions.len()]);
        let uvs: Vec<[f32; 2]> = reader
            .read_tex_coords(0)
            .map(|tc| tc.into_f32().collect())
            .unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]);

        let mat_idx = prim.material().index().unwrap_or(0) as u32;
        let bucket = by_material.entry(mat_idx).or_insert_with(|| RawMeshInput {
            vertices: Vec::new(),
            indices: Vec::new(),
        });

        let base_vert = bucket.vertices.len() as u32;
        for (i, &pos) in positions.iter().enumerate() {
            let n = normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]);
            bucket.vertices.push(RawVertex {
                pos: transform_point(world, pos),
                normal: transform_normal(nm, n),
                uv: uvs.get(i).copied().unwrap_or([0.0, 0.0]),
            });
        }

        let raw_idx: Vec<u32> = if let Some(read_idx) = reader.read_indices() {
            read_idx.into_u32().map(|idx| base_vert + idx).collect()
        } else {
            (0..positions.len() as u32).map(|i| base_vert + i).collect()
        };

        let mut push_tri = |a: u32, b: u32, c: u32| {
            if flip_winding {
                bucket.indices.extend_from_slice(&[a, c, b]);
            } else {
                bucket.indices.extend_from_slice(&[a, b, c]);
            }
        };

        match prim.mode() {
            gltf::mesh::Mode::Triangles => {
                for tri in raw_idx.as_chunks::<3>().0 {
                    push_tri(tri[0], tri[1], tri[2]);
                }
            }
            gltf::mesh::Mode::TriangleStrip => {
                for w in 2..raw_idx.len() {
                    if (w & 1) == 0 {
                        push_tri(raw_idx[w - 2], raw_idx[w - 1], raw_idx[w]);
                    } else {
                        push_tri(raw_idx[w - 1], raw_idx[w - 2], raw_idx[w]);
                    }
                }
            }
            gltf::mesh::Mode::TriangleFan => {
                for w in 2..raw_idx.len() {
                    push_tri(raw_idx[0], raw_idx[w - 1], raw_idx[w]);
                }
            }
            other => {
                return Err(format!("unsupported glTF primitive mode: {other:?}"));
            }
        }
    }
    Ok(())
}

fn visit_gltf_node(
    node: gltf::Node<'_>,
    parent_world: [[f32; 4]; 4],
    buffers: &[gltf::buffer::Data],
    by_material: &mut std::collections::BTreeMap<u32, RawMeshInput>,
) -> Result<(), String> {
    let world = mul_mat4_col(parent_world, node.transform().matrix());
    if let Some(mesh) = node.mesh() {
        append_gltf_mesh(mesh, world, buffers, by_material)?;
    }
    for child in node.children() {
        visit_gltf_node(child, world, buffers, by_material)?;
    }
    Ok(())
}

/// Imports all meshes from a `.gltf` or `.glb` file applying full node transform hierarchies
/// and preserving per-primitive `material_index` across VU1 chunks.
pub fn cook_gltf_file_to_ps2mesh(path: &Path) -> Result<CookedMesh, String> {
    let (doc, buffers, _images) =
        gltf::import(path).map_err(|e| format!("failed to import glTF '{}': {e}", path.display()))?;

    let mut by_material = std::collections::BTreeMap::new();
    let mut visited_any_scene_node = false;

    for scene in doc.scenes() {
        for node in scene.nodes() {
            visited_any_scene_node = true;
            visit_gltf_node(node, IDENTITY_4X4, &buffers, &mut by_material)?;
        }
    }

    if !visited_any_scene_node || by_material.is_empty() {
        for mesh in doc.meshes() {
            append_gltf_mesh(mesh, IDENTITY_4X4, &buffers, &mut by_material)?;
        }
    }

    let submeshes: Vec<(u32, &RawMeshInput)> = by_material
        .iter()
        .map(|(&mat, raw)| (mat, raw))
        .collect();
    cook_submeshes_to_ps2mesh(&submeshes)
}

/// Parses a serialized `.ps2mesh` binary back into header, VU1 chunk descriptors, and packed vertices.
pub fn parse_ps2mesh(bytes: &[u8]) -> Result<CookedMesh, String> {
    let header = Ps2MeshHeader::from_le_bytes(bytes).map_err(|e| format!("invalid .ps2mesh: {e:?}"))?;
    let pos_scale = f32::from_bits(header.reserved[0]);
    let chunks_start = Ps2MeshHeader::SIZE;
    let chunks_bytes = (header.vu_chunk_count as usize)
        .checked_mul(Ps2VuChunkDesc::SIZE)
        .ok_or_else(|| "corrupt .ps2mesh chunk count overflow".to_string())?;
    let verts_start = chunks_start
        .checked_add(chunks_bytes)
        .ok_or_else(|| "corrupt .ps2mesh vertex offset overflow".to_string())?;
    let verts_bytes = (header.vertex_count as usize)
        .checked_mul(Ps2VertexPacked::SIZE)
        .ok_or_else(|| "corrupt .ps2mesh vertex count overflow".to_string())?;
    let total_bytes = verts_start
        .checked_add(verts_bytes)
        .ok_or_else(|| "corrupt .ps2mesh total size overflow".to_string())?;
    if bytes.len() < total_bytes {
        return Err("truncated .ps2mesh payload".into());
    }

    let mut chunks = Vec::with_capacity(header.vu_chunk_count as usize);
    for i in 0..header.vu_chunk_count as usize {
        let off = chunks_start + i * Ps2VuChunkDesc::SIZE;
        chunks.push(
            Ps2VuChunkDesc::from_le_bytes(&bytes[off..off + Ps2VuChunkDesc::SIZE])
                .map_err(|e| format!("corrupt chunk {i}: {e:?}"))?,
        );
    }

    let mut vertices = Vec::with_capacity(header.vertex_count as usize);
    for i in 0..header.vertex_count as usize {
        let off = verts_start + i * Ps2VertexPacked::SIZE;
        vertices.push(
            Ps2VertexPacked::from_le_bytes(&bytes[off..off + Ps2VertexPacked::SIZE])
                .map_err(|e| format!("corrupt vertex {i}: {e:?}"))?,
        );
    }

    Ok(CookedMesh {
        header,
        pos_scale,
        chunks,
        vertices,
    })
}
