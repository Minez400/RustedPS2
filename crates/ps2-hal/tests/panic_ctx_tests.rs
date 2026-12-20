use ps2_hal::panic_ctx::{
    dmac_channel_name, exc_code_name, reset_panic_guard_for_test, try_enter_panic, PanicKind,
    PanicSnapshot,
};
use ps2_hal::syscall::{DMAC_BUS_ERR, SYS_SET_VCOMMON_HANDLER, SYS_SET_VTLB_REFILL_HANDLER};

#[test]
fn panic_snapshot_formats_utf8_safely_and_guards_reentrancy() {
    assert_eq!(SYS_SET_VTLB_REFILL_HANDLER, 0x0D);
    assert_eq!(SYS_SET_VCOMMON_HANDLER, 0x0E);
    assert_eq!(DMAC_BUS_ERR, 15);
    assert_eq!(exc_code_name(2), "TLB LOAD / IFETCH");
    assert_eq!(exc_code_name(4), "ADDRESS ERROR (LOAD)");
    assert_eq!(exc_code_name(10), "RESERVED INSTRUCTION");
    assert_eq!(dmac_channel_name(5), "SIF0 (IOP->EE)");
    assert_eq!(dmac_channel_name(15), "DMAC BUSERR");

    let mut snap = PanicSnapshot::empty();
    snap.kind = PanicKind::RustPanic;
    snap.set_file("examples/ps2-browser/src/main.rs");
    snap.line = 42;
    snap.col = 9;
    // Multi-byte UTF-8 truncation must land on a valid char boundary
    let long = "é".repeat(200);
    snap.set_msg(&long);
    assert!(core::str::from_utf8(snap.msg_str().as_bytes()).is_ok());
    assert!(snap.msg_str().len() <= 256);
    assert_eq!(snap.file_str(), "examples/ps2-browser/src/main.rs");

    reset_panic_guard_for_test();
    assert!(try_enter_panic());
    assert!(!try_enter_panic());
    reset_panic_guard_for_test();
}

#[test]
fn ee_dmac_channel_table_and_dma_address_validator_match_r5900_hardware() {
    use ps2_hal::dmac::{is_valid_ee_dma_addr, EE_DMAC_CHANNELS};

    // Exactly 10 EE DMAC channels (0..=9); FROM_IPU(3), SIF0(5), SIF2(7) have no TADR register
    assert_eq!(EE_DMAC_CHANNELS.len(), 10);
    for &(ch, expected_tadr) in &[
        (0u8, true),
        (1, true),
        (2, true),
        (3, false),
        (4, true),
        (5, false),
        (6, true),
        (7, false),
        (8, true),
        (9, true),
    ] {
        let entry = EE_DMAC_CHANNELS
            .iter()
            .find(|c| c.ch == ch)
            .expect("channel present");
        assert_eq!(entry.has_tadr, expected_tadr, "channel {ch} has_tadr mismatch");
    }

    let ram32 = 32 * 1024 * 1024;
    let ram128 = 128 * 1024 * 1024;
    // Main EE RAM
    assert!(is_valid_ee_dma_addr(0x0010_0000, ram32));
    assert!(is_valid_ee_dma_addr(0x01FF_FFF0, ram32));
    assert!(!is_valid_ee_dma_addr(0x0200_0000, ram32));
    assert!(is_valid_ee_dma_addr(0x0200_0000, ram128));
    // Illegal addresses from real crash and unencoded CPU scratchpad address
    assert!(!is_valid_ee_dma_addr(0x1A55_5760, ram32));
    assert!(!is_valid_ee_dma_addr(0x7000_0000, ram32));
    // EE DMAC Scratchpad encoding uses bit 31 (`0x8000_0000 | offset < 0x4000`)
    assert!(is_valid_ee_dma_addr(0x8000_0000, ram32));
    assert!(is_valid_ee_dma_addr(0x8000_3FF0, ram32));
    assert!(!is_valid_ee_dma_addr(0x8000_4000, ram32));
    assert!(!is_valid_ee_dma_addr(0x8010_0000, ram32));
}
