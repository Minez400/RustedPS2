use ps2_hal::dmac::{
    D3_FROM_IPU_BASE, D4_TO_IPU_BASE, D8_FROM_SPR_BASE, D9_TO_SPR_BASE, SADR_OFFSET,
};
use ps2_io::ipu::{
    encode_bclr, encode_bdec, encode_csc, encode_fdec, encode_setiq, parse_mpeg_sequence_header,
    IpuBpStatus, IPU_BP, IPU_CMD, IPU_CTRL, IPU_IN_FIFO, IPU_OUT_FIFO, IPU_TOP,
};

#[test]
fn dmac_spr_ipu_and_ipu_registers_match_ps2sdk_ee_regs() {
    assert_eq!(D3_FROM_IPU_BASE, 0x1000_B000);
    assert_eq!(D4_TO_IPU_BASE, 0x1000_B400);
    assert_eq!(D8_FROM_SPR_BASE, 0x1000_D000);
    assert_eq!(D9_TO_SPR_BASE, 0x1000_D400);
    assert_eq!(SADR_OFFSET, 0x80);

    assert_eq!(IPU_CMD, 0x1000_2000);
    assert_eq!(IPU_CTRL, 0x1000_2010);
    assert_eq!(IPU_BP, 0x1000_2020);
    assert_eq!(IPU_TOP, 0x1000_2030);
    assert_eq!(IPU_OUT_FIFO, 0x1000_7000);
    assert_eq!(IPU_IN_FIFO, 0x1000_7010);

    assert_eq!(encode_bclr(16), 0x0000_0010);
    assert_eq!(encode_bdec(1, 0, 1, 12), 0x2000_0000 | (1 << 27) | (1 << 25) | (12 << 16));
    assert_eq!(encode_fdec(24), 0x4000_0018);
    assert_eq!(encode_setiq(1), 0x5800_0000);
    assert_eq!(encode_csc(120, false, true), 0x7400_0078);

    let bp = IpuBpStatus::from_raw((2 << 16) | (4 << 8) | 16);
    assert_eq!(bp.bp_bits, 16);
    assert_eq!(bp.ifc_qwords, 4);
    assert_eq!(bp.fp_qwords, 2);
    assert_eq!(bp.total_qw_to_rewind(), 6);
}

#[test]
fn mpeg_sequence_header_parser_extracts_resolution_and_framerate() {
    // Start code 0x000001B3 followed by width=640 (0x280), height=448 (0x1C0), aspect=2, fps=4 (29.97)
    // 12-bit w=0x280, 12-bit h=0x1C0 -> [0x28, 0x01, 0xC0], aspect|fps byte = 0x24
    let seq = [0x00, 0x00, 0x01, 0xB3, 0x28, 0x01, 0xC0, 0x24];
    let hdr = parse_mpeg_sequence_header(&seq).expect("parse sequence header");
    assert_eq!(hdr.width, 640);
    assert_eq!(hdr.height, 448);
    assert_eq!(hdr.aspect_code, 2);
    assert_eq!(hdr.fps_code, 4);
}
