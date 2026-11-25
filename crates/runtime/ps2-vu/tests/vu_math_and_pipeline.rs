use core::mem::{align_of, size_of};

use ps2_dma::chain::DmaChainBuilder;
use ps2_formats::Qword;
use ps2_vu::math::{Frustum, Mat4, Vec4};
use ps2_vu::trig::{cos_f32, sin_f32, sqrt_f32};
use ps2_vu::vu1::{
    append_mpg_upload_chain, Vu1DoubleBufferLayout, Vu1ProgramManager, VU1_DATA_MEM_QWORDS,
};

#[test]
fn vec4_and_mat4_enforce_16_byte_vu_alignment_and_accurate_transforms() {
    assert_eq!(align_of::<Vec4>(), 16);
    assert_eq!(size_of::<Vec4>(), 16);
    assert_eq!(align_of::<Mat4>(), 16);
    assert_eq!(size_of::<Mat4>(), 64);

    assert!((sin_f32(core::f32::consts::FRAC_PI_2) - 1.0).abs() < 0.002);
    assert!(cos_f32(core::f32::consts::FRAC_PI_2).abs() < 0.002);
    assert!((sqrt_f32(9.0) - 3.0).abs() < 1e-4);

    let t = Mat4::translation(3.0, -2.0, 5.0);
    let p = t.mul_vec4(Vec4::new(1.0, 2.0, 3.0, 1.0));
    assert!((p.x - 4.0).abs() < 1e-5);
    assert!((p.y - 0.0).abs() < 1e-5);
    assert!((p.z - 8.0).abs() < 1e-5);

    // 90-degree Y rotation maps (1, 0, 0) -> (0, 0, -1)
    let rot_y = Mat4::rotation_y(core::f32::consts::FRAC_PI_2);
    let r = rot_y.mul_vec4(Vec4::new(1.0, 0.0, 0.0, 1.0));
    assert!(r.x.abs() < 0.002);
    assert!((r.z + 1.0).abs() < 0.002);

    // Frustum culling accepts sphere in front of camera, rejects sphere behind camera
    let proj = Mat4::perspective(core::f32::consts::FRAC_PI_3, 4.0 / 3.0, 0.5, 100.0);
    let frustum = Frustum::from_mvp(&proj);
    assert!(frustum.intersects_sphere(Vec4::new(0.0, 0.0, -10.0, 1.0), 1.0));
    assert!(!frustum.intersects_sphere(Vec4::new(0.0, 0.0, 15.0, 1.0), 1.0));
}

#[test]
fn vu1_double_buffer_layout_fits_within_1024_qwords_and_splits_large_mpg() {
    // Reserve 16 qwords for MVP/light constants; each vertex uses 3 qwords (ST, RGBAQ, XYZ2)
    let layout = Vu1DoubleBufferLayout::compute(16, 3, 2).expect("valid layout");
    assert_eq!(layout.base, 16);
    assert_eq!(layout.offset, (VU1_DATA_MEM_QWORDS - 16) / 2);
    assert!(layout.base + layout.offset * 2 <= VU1_DATA_MEM_QWORDS);
    assert!(layout.max_vertices_per_batch >= 80);

    // Manager deduplicates already-resident microprograms
    let mut mgr = Vu1ProgramManager::<4>::new();
    let slot = mgr.register(1, 0, 64).expect("slot fits");
    assert!(mgr.needs_upload(1));
    mgr.mark_uploaded(slot);
    assert!(!mgr.needs_upload(1));

    // 300 64-bit instructions (> 256 MPG limit) must split into 2 MPG chunks (256 + 44)
    let microcode = [0x0000_0000_8000_033Cu64; 300];
    let mut backing = [Qword::ZERO; 256];
    let mut chain = DmaChainBuilder::new(&mut backing);
    let chunks = append_mpg_upload_chain(&mut chain, 0, &microcode).expect("mpg chain fits");
    assert_eq!(chunks, 2);
    let finalized = chain.finish_end().expect("end");
    // 2 * (CNT + VIF-MPG-hdr) + 150 payload qwords + END = 155 qwords
    assert_eq!(finalized.len(), 155);
}
