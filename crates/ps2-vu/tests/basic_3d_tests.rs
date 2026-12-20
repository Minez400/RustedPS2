use ps2_formats::{Ps2VertexPacked, Qword};
use ps2_vu::basic_3d::{Vu1Basic3dBatcher, VU1_CONSTANTS_QWORDS};
use ps2_vu::math::Mat4;

#[test]
fn vu1_basic_3d_batcher_builds_valid_vif1_double_buffer_dma_chain() {
    let batcher = Vu1Basic3dBatcher::new();
    assert_eq!(batcher.layout.base, VU1_CONSTANTS_QWORDS);
    assert!(batcher.layout.max_vertices_per_batch >= 72);

    let mvp = Mat4::IDENTITY;
    let light_dir = [0.0, 1.0, 0.0, 0.0];
    let light_col = [1.0, 1.0, 1.0, 1.0];
    let verts = [
        Ps2VertexPacked::new([-1000, -1000, 0], [0, 0, 127], [0, 0], true),
        Ps2VertexPacked::new([1000, -1000, 0], [0, 0, 127], [4096, 0], true),
        Ps2VertexPacked::new([0, 1000, 0], [0, 0, 127], [2048, 4096], false),
    ];

    let mut qwords = [Qword::ZERO; 64];
    let chain = batcher
        .build_vif1_batch_chain(&mut qwords, &mvp, 0.001, light_dir, light_col, &verts)
        .expect("build vif1 batch");
    assert!(!chain.is_empty());
    assert!(chain.len() < 64);
}
