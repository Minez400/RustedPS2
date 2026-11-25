use ps2_dma::chain::{DmaChainBuilder, DmaError};
use ps2_dma::vif::{UnpackFormat, VifCode};
use ps2_formats::Qword;
use ps2_hal::dmac::DmaTagId;

#[test]
fn vif_codes_match_ps2tek_32bit_layouts() {
    assert_eq!(VifCode::nop().raw(), 0x0000_0000);
    // STCYCL(cl=1, wl=4): CMD=0x01 [24..31], WL=4 [8..15], CL=1 [0..7]
    assert_eq!(VifCode::stcycl(1, 4).raw(), 0x0100_0401);
    assert_eq!(VifCode::offset(512).raw(), 0x0200_0200);
    assert_eq!(VifCode::base(16).raw(), 0x0300_0010);
    assert_eq!(VifCode::itop(64).raw(), 0x0400_0040);
    assert_eq!(VifCode::flushe().raw(), 0x1000_0000);
    assert_eq!(VifCode::flush().raw(), 0x1100_0000);
    assert_eq!(VifCode::flusha().raw(), 0x1300_0000);
    assert_eq!(VifCode::mscal(0x0020).raw(), 0x1400_0020);
    assert_eq!(VifCode::mscnt().raw(), 0x1700_0000);
    // MPG(addr_8b=0x10, num_64b=128): CMD=0x4A, NUM=128 (0x80), IMM=0x10
    assert_eq!(VifCode::mpg(0x10, 128).raw(), 0x4A80_0010);
    // DIRECT(qwc=12): CMD=0x50, IMM=12
    assert_eq!(VifCode::direct(12).raw(), 0x5000_000C);

    // UNPACK V4_16 (0x6D), num=32 (0x20), addr=0x004, unsigned=true (bit 14), tops_relative=true (bit 15)
    let unpack = VifCode::unpack(UnpackFormat::V4_16, 32, 0x004, true, true, false);
    assert_eq!(unpack.raw(), 0x6D20_C004);
}

#[test]
fn dma_chain_builder_backpatches_cnt_ref_direct_and_end() {
    let mut backing = [Qword::ZERO; 16];
    let mut chain = DmaChainBuilder::new(&mut backing);

    // Inline CNT block with 2 payload qwords
    chain.begin_cnt().expect("cnt start");
    chain.push_qword(Qword::from_u64_pair(0xAA, 0xBB)).expect("q1");
    chain.push_qword(Qword::from_u64_pair(0xCC, 0xDD)).expect("q2");
    chain.end_cnt().expect("cnt end");

    // Zero-copy REF pointing to external cooked geometry at 0x0020_0000 (10 qwords)
    chain.push_ref(0x0020_0000, 10, false).expect("ref");

    // Path 2 VIF1 DIRECT inline GIF payload (1 qword)
    let gif_payload = [Qword::from_u64_pair(0x1234, 0x5678)];
    chain.push_vif_direct_gif(&gif_payload).expect("direct");

    let finalized = chain.finish_end().expect("end");
    // Layout: [CNT(2), q1, q2, REF(10), CNT(2), [NOP*3, DIRECT(1)], gif_payload, END(0)] = 8 qwords
    assert_eq!(finalized.len(), 8);

    // Verify CNT tag at slot 0: ID=Cnt(1) << 28 | QWC=2
    assert_eq!(finalized[0].lo(), 2u64 | ((DmaTagId::Cnt as u64) << 28));
    // Verify REF tag at slot 3: ID=Ref(3) << 28 | QWC=10 | ADDR=0x0020_0000 << 32
    assert_eq!(
        finalized[3].lo(),
        10u64 | ((DmaTagId::Ref as u64) << 28) | (0x0020_0000u64 << 32)
    );
    // Verify VIF1 DIRECT header qword at slot 5: [NOP, NOP, NOP, DIRECT(1)]
    assert_eq!(finalized[5], Qword::from_u32_quad(0, 0, 0, VifCode::direct(1).raw()));
    assert_eq!(finalized[6], gif_payload[0]);
    assert_eq!(finalized[7].lo(), (DmaTagId::End as u64) << 28);
}

#[test]
fn dma_chain_rejects_overflow_and_mismatched_cnt() {
    let mut small = [Qword::ZERO; 2];
    let mut chain = DmaChainBuilder::new(&mut small);
    assert_eq!(chain.end_cnt(), Err(DmaError::NoOpenCntBlock));
    chain.begin_cnt().expect("ok");
    chain.push_qword(Qword::ZERO).expect("ok");
    assert_eq!(chain.push_qword(Qword::ZERO), Err(DmaError::BufferFull));
}
