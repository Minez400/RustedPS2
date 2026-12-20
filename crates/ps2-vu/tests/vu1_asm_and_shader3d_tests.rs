use ps2_dma::chain::DmaChainBuilder;
use ps2_formats::Qword;
use ps2_vu::math::{Mat4, Vec4};
use ps2_vu::vu1_asm::{Dest, Field, Vf, Vi, VuProgramBuilder};
use ps2_vu::vu1_shader3d::{
    build_lit_3d_vu1_program, Vu1LitConstants, Vu1LitVertex, Vu1Shader3dBatcher,
};

#[test]
fn vu1_assembler_encodes_verified_naken_asm_opcodes() {
    // NOP upper = 0x0000_02FF, NOP lower = 0x8000_033C
    let mut prog = VuProgramBuilder::<8>::new();
    prog.nop_nop().unwrap();
    assert_eq!(prog.bundles()[0].lower(), 0x8000_033C);
    assert_eq!(prog.bundles()[0].upper(), 0x0000_02FF);

    // E-bit NOP: E = 8 << 27 = 0x4000_0000 -> 0x4000_02FF
    prog.nop_e_nop().unwrap();
    assert_eq!(prog.bundles()[1].upper(), 0x4000_02FF);

    // `mulax.xyzw ACC, VF01, VF02x` -> base 0x0000_01BC | dest(0xF<<21) | fs(1<<11) | ft(2<<16)
    prog.push(
        ps2_vu::vu1_asm::upper::mulax(Dest::XYZW, Vf(1), Vf(2)),
        ps2_vu::vu1_asm::lower::xgkick(Vi(5)),
    )
    .unwrap();
    assert_eq!(
        prog.bundles()[2].upper(),
        0x0000_01BC | (0xF << 21) | (1 << 11) | (2 << 16)
    );
    assert_eq!(
        prog.bundles()[2].lower(),
        0x8000_06FC | (5 << 11)
    );

    let _ = Field::X;
}

#[test]
fn vu1_lit_3d_program_builds_valid_mpg_and_vif1_draw_chains() {
    let prog = build_lit_3d_vu1_program();
    assert!(prog.len() >= 25 && prog.len() <= 128);

    let mut mpg_buf = [Qword::ZERO; 128];
    let mut chain = DmaChainBuilder::new(&mut mpg_buf);
    prog.append_mpg_chain(&mut chain, 0).expect("append mpg");
    chain.finish_end().expect("finish mpg chain");
    assert_eq!(chain.qword_len(), prog.len().div_ceil(2) + 3);

    let batcher = Vu1Shader3dBatcher::new();
    let consts = Vu1LitConstants {
        mvp: Mat4::IDENTITY,
        screen_scale: [320.0, -224.0, 65535.0, 0.0],
        screen_offset: [2048.0, 2048.0, 0.0, 0.0],
        ambient: [0.2, 0.2, 0.25, 1.0],
        light0_dir: [0.0, 1.0, 0.0, 0.0],
        light0_col: [0.8, 0.8, 0.8, 0.0],
        light1_dir: [1.0, 0.0, 0.0, 0.0],
        light1_col: [0.2, 0.3, 0.4, 0.0],
    };
    let verts = [
        Vu1LitVertex::new(Vec4::point(-1.0, 0.0, 0.0), Vec4::dir(0.0, 1.0, 0.0), 0.0, 0.0, [1.0; 4]),
        Vu1LitVertex::new(Vec4::point(1.0, 0.0, 0.0), Vec4::dir(0.0, 1.0, 0.0), 1.0, 0.0, [1.0; 4]),
        Vu1LitVertex::new(Vec4::point(0.0, 1.0, 0.0), Vec4::dir(0.0, 1.0, 0.0), 0.5, 1.0, [1.0; 4]),
    ];

    let mut draw_buf = [Qword::ZERO; 128];
    let pkt = batcher
        .build_draw_chain(&mut draw_buf, &consts, &verts, 0x1000_0000_0000_8000)
        .expect("build VU1 draw chain");
    assert!(pkt.len() >= 18);
}

#[test]
fn mat4_from_trs_euler_matches_chained_matrix_multiplication() {
    let pos = [1.5, -2.25, 4.0];
    let rot = [0.35, -0.8, 0.55];
    let scale = [2.0, 0.75, 1.25];

    let fast = Mat4::from_trs_euler(pos, rot, scale);
    let s = Mat4 {
        cols: [
            Vec4::new(scale[0], 0.0, 0.0, 0.0),
            Vec4::new(0.0, scale[1], 0.0, 0.0),
            Vec4::new(0.0, 0.0, scale[2], 0.0),
            Vec4::new(0.0, 0.0, 0.0, 1.0),
        ],
    };
    let slow = Mat4::translation(pos[0], pos[1], pos[2])
        .mul_mat4(&Mat4::rotation_y(rot[1]))
        .mul_mat4(&Mat4::rotation_x(rot[0]))
        .mul_mat4(&Mat4::rotation_z(rot[2]))
        .mul_mat4(&s);

    for c in 0..4 {
        assert!((fast.cols[c].x - slow.cols[c].x).abs() < 1e-5);
        assert!((fast.cols[c].y - slow.cols[c].y).abs() < 1e-5);
        assert!((fast.cols[c].z - slow.cols[c].z).abs() < 1e-5);
        assert!((fast.cols[c].w - slow.cols[c].w).abs() < 1e-5);
    }
}

#[test]
fn vu_math_and_trig_handle_extremes_nonuniform_normals_and_fcset() {
    use core::f32::consts::FRAC_PI_2;
    use ps2_vu::trig::{sin_f32, sqrt_f32, tan_f32};
    use ps2_vu::vu1_asm::lower;

    assert_eq!(lower::fcset(0), 0x2200_0000);
    assert_eq!(lower::fcset(0x0012_3456), 0x2212_3456);

    assert_eq!(sqrt_f32(0.0), 0.0);
    assert_eq!(sqrt_f32(-4.0), 0.0);
    assert_eq!(sqrt_f32(f32::NAN), 0.0);
    assert!(sqrt_f32(f32::INFINITY).is_infinite());
    let sub = 1.0e-40_f32;
    assert!((sqrt_f32(sub) - 1.0e-20).abs() < 1e-22);

    assert_eq!(sin_f32(f32::NAN), 0.0);
    assert_eq!(sin_f32(1.0e10), 0.0);
    let t = tan_f32(FRAC_PI_2);
    assert!(t.is_finite());

    let huge = Vec4::dir(1.0e35, 0.0, 0.0).normalize3();
    assert!((huge.x - 1.0).abs() < 1e-5 && huge.y.abs() < 1e-5);

    let m = Mat4::from_trs_euler([0.0; 3], [0.0; 3], [2.0, 0.5, 1.0]);
    let n = m.transform_normal3(Vec4::dir(1.0, 1.0, 0.0)).normalize3();
    // Inverse-transpose scales X by 0.5 and Y by 2.0 => ratio Y/X = 4.0
    assert!((n.y / n.x - 4.0).abs() < 1e-4, "got normal {:?}", n);
}
