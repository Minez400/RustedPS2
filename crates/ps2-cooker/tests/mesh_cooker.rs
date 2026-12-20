use ps2_cooker::mesh::{
    cook_raw_mesh_to_ps2mesh, parse_ps2mesh, stripify_with_adc, RawMeshInput, RawVertex,
    MAX_VU1_CHUNK_VERTS,
};

fn build_grid_mesh(cols: usize, rows: usize) -> RawMeshInput {
    let mut vertices = Vec::new();
    for y in 0..=rows {
        for x in 0..=cols {
            vertices.push(RawVertex {
                pos: [x as f32 - (cols as f32 * 0.5), y as f32 - (rows as f32 * 0.5), 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [x as f32 / cols as f32, y as f32 / rows as f32],
            });
        }
    }
    let mut indices = Vec::new();
    let stride = cols + 1;
    for y in 0..rows {
        for x in 0..cols {
            let i0 = (y * stride + x) as u32;
            let i1 = i0 + 1;
            let i2 = i0 + stride as u32;
            let i3 = i2 + 1;
            indices.extend_from_slice(&[i0, i1, i3, i0, i3, i2]);
        }
    }
    RawMeshInput { vertices, indices }
}

#[test]
fn stripifier_compresses_grid_with_gs_adc_flags_and_preserves_every_triangle() {
    let grid = build_grid_mesh(6, 6); // 72 triangles -> 216 list vertices
    let tri_count = grid.indices.len() / 3;
    let strip = stripify_with_adc(&grid.indices);

    // Strips must meaningfully cut vertex submissions compared to raw triangle lists!
    assert!(
        strip.len() < grid.indices.len(),
        "expected strip ({}) < raw list ({})",
        strip.len(),
        grid.indices.len()
    );

    // Count kicked triangles (vertices with adc_skip == false)
    let kicked_tris = strip.iter().filter(|sv| !sv.adc_skip).count();
    assert_eq!(kicked_tris, tri_count, "every input triangle must be kicked once");
}

#[test]
fn mesh_cooker_splits_into_vu1_chunks_and_round_trips_binary() {
    let grid = build_grid_mesh(8, 8); // 128 triangles -> requires multiple VU1 chunks
    let cooked = cook_raw_mesh_to_ps2mesh(&grid, 0).expect("cook mesh");

    assert!(cooked.chunks.len() >= 2, "large mesh must split into multiple VU1 chunks");
    for ch in &cooked.chunks {
        assert!(ch.vertex_count as usize <= MAX_VU1_CHUNK_VERTS);
        assert!(ch.bounding_sphere[3] > 0.0, "bounding sphere radius must be positive");
    }

    let bytes = cooked.to_bytes();
    assert_eq!(bytes.len() % 16, 0, "DMA 16-byte alignment required");
    let decoded = parse_ps2mesh(&bytes).expect("round-trip ps2mesh");
    assert_eq!(decoded.header, cooked.header);
    assert_eq!(decoded.chunks, cooked.chunks);
    assert_eq!(decoded.vertices, cooked.vertices);

    // Verify every chunk kicks valid triangles and total kicked triangles equals input triangle count
    let mut kicked = 0usize;
    for ch in &cooked.chunks {
        let start = ch.vertex_offset as usize;
        let end = start + ch.vertex_count as usize;
        let slice = &cooked.vertices[start..end];
        assert!(slice.len() >= 3, "no orphaned 1-2 vertex chunk allowed");
        assert!(slice[0].is_adc_skip() && slice[1].is_adc_skip(), "each VU1 chunk must seed 2 ADC-skip vertices");
        kicked += slice.iter().filter(|v| !v.is_adc_skip()).count();
    }
    assert_eq!(kicked, grid.indices.len() / 3, "exact triangle count preserved across chunk splits");
}
