use ps2_formats::{PixelStorageMode, Qword, Rgba32};
use ps2_hal::arena::BumpArena;
use ps2_hal::dmac::{DmaTag, DmaTagId};
use ps2_hal::gif::{GifMode, GifPacket, GifTag, GIF_REG_AD};
use ps2_hal::gs_priv::{
    encode_dispfb, encode_display, encode_pmode, encode_smode2, PMODE_RC1_RC2_FILTERED,
    PMODE_RC2_DEFAULT, SMODE2_NTSC_448I_FIELD, SMODE2_PROGRESSIVE_480P,
};
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_frame, encode_scissor, encode_xyoffset, encode_xyz2,
    AlphaTestMethod, GsPrimConfig, GsPrimType, GsReg, GsTestConfig,
};

#[test]
fn dma_tag_encodes_verified_ps2_bit_layout() {
    // CNT (ID=1) at bits 28..30, QWC=5 at bits 0..15, IRQ=1 at bit 31, ADDR=0x0010_2000 at bits 32..62, SPR=1 at bit 63
    let tag = DmaTag::new(DmaTagId::Cnt, 5, 0x0010_2000, true, true);
    let expected_lo: u64 = 5u64
        | (1u64 << 28)
        | (1u64 << 31)
        | (0x0010_2000u64 << 32)
        | (1u64 << 63);
    assert_eq!(tag.as_qword().lo(), expected_lo);
    assert_eq!(tag.as_qword().hi(), 0);

    let end_tag = DmaTag::end(12);
    assert_eq!(end_tag.as_qword().lo(), 12u64 | (7u64 << 28));
}

#[test]
fn gif_tag_and_packet_builder_encode_ad_pairs_safely() {
    let tag = GifTag::packed_ad(4, true);
    // NLOOP=4 [0..14], EOP=1 [15], FLG=0(PACKED) [58..59], NREG=1 [60..63], REGS[0]=0x0E (A+D) [64..67]
    let expected_lo: u64 = 4u64 | (1u64 << 15) | (1u64 << 60);
    assert_eq!(tag.as_qword().lo(), expected_lo);
    assert_eq!(tag.as_qword().hi(), GIF_REG_AD as u64);

    let image_tag = GifTag::new(100, true, false, 0, GifMode::Image, 0, 0);
    assert_eq!(image_tag.as_qword().lo(), 100u64 | (1u64 << 15) | (2u64 << 58));

    let mut pkt = GifPacket::<8>::new();
    pkt.push_ad(GsReg::Prmodecont, 1).expect("fits");
    pkt.push_ad(GsReg::Rgbaq, Rgba32::WHITE.to_gs_rgbaq(1.0))
        .expect("fits");
    let slice = pkt.finish_eop();
    // 1 GIFtag qword + 2 A+D qwords
    assert_eq!(slice.len(), 3);
    assert_eq!(slice[0].lo(), 2u64 | (1u64 << 15) | (1u64 << 60));
    assert_eq!(slice[1].lo(), 1);
    assert_eq!(slice[1].hi(), GsReg::Prmodecont as u64);
}

#[test]
fn gs_privileged_and_general_registers_match_ps2tek_bitfields() {
    // PMODE & SMODE2: verify RC2 default, RC1+RC2 flicker filter, 448i FIELD, and 480p progressive
    assert_eq!(PMODE_RC2_DEFAULT, 0x8046);
    assert_eq!(PMODE_RC1_RC2_FILTERED, 0x4027);
    assert_eq!(
        encode_pmode(false, true, 1, true, false, false, 0x80),
        (1 << 1) | (1 << 2) | (1 << 5) | (0x80 << 8)
    );
    assert_eq!(SMODE2_NTSC_448I_FIELD, 0b01);
    assert_eq!(SMODE2_PROGRESSIVE_480P, 0b10);
    assert_eq!(encode_smode2(true, true, 0), 0b11);
    // DISPFB2: FBP=0, FBW=10 (640/64), PSM=PSMCT32(0), DBX=0, DBY=0
    assert_eq!(encode_dispfb(0, 10, PixelStorageMode::Psmct32, 0, 0), 10 << 9);
    // DISPLAY2: DX=636, DY=50, MAGH=3, MAGV=0, DW=2559, DH=447
    let disp = encode_display(636, 50, 3, 0, 2559, 447);
    assert_eq!(
        disp,
        636u64 | (50u64 << 12) | (3u64 << 23) | (2559u64 << 32) | (447u64 << 44)
    );

    // XYOFFSET_1: OFX in bits [0..15], OFY in bits [32..47] (verified against gsKit/ps2tek!)
    let ofx = coord_to_gs_fixed4(2048.0, 0.0);
    let ofy = coord_to_gs_fixed4(2048.0, 0.0);
    assert_eq!(ofx, 2048 * 16);
    assert_eq!(encode_xyoffset(ofx, ofy), (ofx as u64) | ((ofy as u64) << 32));

    // FRAME_1: FBP=0, FBW=10 (640/64), PSM=PSMCT32, FBMSK=0
    assert_eq!(encode_frame(0, 10, PixelStorageMode::Psmct32, 0), 10u64 << 16);

    // SCISSOR_1: (0,0)-(639,447)
    assert_eq!(
        encode_scissor(0, 639, 0, 447),
        (639u64 << 16) | (447u64 << 48)
    );

    // PRIM: Triangle (3), Gouraud IIP=1 (bit 3)
    assert_eq!(
        GsPrimConfig::gouraud(GsPrimType::Triangle).encode(),
        3u64 | (1u64 << 3)
    );

    // XYZ2: X[0..15], Y[16..31], Z[32..63]
    assert_eq!(
        encode_xyz2(0x8000, 0x7000, 0x0012_3456),
        0x8000u64 | (0x7000u64 << 16) | (0x0012_3456u64 << 32)
    );

    // TEST_1: ZTE=1 (bit 16), ZTST=ALWAYS(1) (bits 17..18), and Alpha GREATER (ATST=6)
    assert_eq!(GsTestConfig::DEPTH_ALWAYS.encode(), (1 << 16) | (1 << 17));
    assert_eq!(AlphaTestMethod::Greater as u8, 6);
    let cutout = GsTestConfig::alpha_greater(0x01);
    assert_eq!(cutout.alpha_test_method, 6);
    assert_eq!(cutout.encode() & 0xF, 1 | (6 << 1));
}

#[test]
fn bump_arena_guarantees_16_byte_alignment_and_clean_exhaustion() {
    let mut backing = [Qword::ZERO; 4]; // 64 bytes
    let mut arena = BumpArena::from_qwords(&mut backing);
    assert_eq!(arena.capacity_bytes(), 64);
    assert_eq!(arena.used_bytes(), 0);

    let first = arena.alloc_qwords(2).expect("32 bytes fit");
    assert_eq!(first.len(), 2);
    assert_eq!((first.as_ptr() as usize) % 16, 0);
    assert_eq!(arena.remaining_bytes(), 32);

    // Requesting 3 qwords (48 bytes) must fail cleanly without moving cursor
    assert!(arena.alloc_qwords(3).is_none());
    assert_eq!(arena.remaining_bytes(), 32);

    // Reset restores full capacity deterministically (VBlank frame reset)
    arena.reset();
    assert_eq!(arena.used_bytes(), 0);
    assert!(arena.alloc_qwords(4).is_some());
}

#[test]
fn bump_arena_supports_multiple_simultaneous_disjoint_mutable_allocations() {
    let mut backing = [Qword::ZERO; 6];
    let mut arena = BumpArena::from_qwords(&mut backing);

    // Pair allocation advances cursor and hands out two live mutable slices at once
    let (p0, p1) = arena.alloc_pair(1, 2).expect("3 qwords fit");
    p0[0] = Qword::from_u64_pair(1, 2);
    p1[1] = Qword::from_u64_pair(3, 4);
    assert_eq!(p0[0].lo(), 1);
    assert_eq!(p1[1].hi(), 4);
    assert_eq!(arena.remaining_bytes(), 3 * 16);

    // Scoped sub-allocator permits unlimited simultaneous mutable slices without unsafe
    {
        let mut scope = arena.scope();
        let a = scope.alloc_qwords(1).expect("a fits");
        let b = scope.alloc_qwords(1).expect("b fits");
        let c = scope.alloc_qwords(1).expect("c fits");
        assert!(scope.alloc_qwords(1).is_none());
        a[0] = Qword::from_u64_pair(10, 0);
        b[0] = Qword::from_u64_pair(20, 0);
        c[0] = Qword::from_u64_pair(30, 0);
        assert_eq!(a[0].lo() + b[0].lo() + c[0].lo(), 60);
    }

    // Consuming into_scope hands out `'a` slices over the remaining backing storage
    let mut owned_scope = arena.into_scope();
    let x = owned_scope.alloc_qwords(2).expect("x fits");
    let y = owned_scope.alloc_qwords(1).expect("y fits");
    x[0] = Qword::from_u64_pair(77, 0);
    y[0] = Qword::from_u64_pair(88, 0);
    assert_eq!(x[0].lo() + y[0].lo(), 165);
}
