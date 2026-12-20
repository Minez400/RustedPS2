use ps2_hal::mem::{EeMemoryLayout, EE_DEVKIT_RAM_BYTES, EE_MAIN_RAM_BYTES};

#[test]
fn ee_memory_layout_scales_dynamically_for_128mb_pcsx2_devkit_mode() {
    let bss_end = 0x0018_0000;
    let stack_size = 0x0004_0000;
    let total_128 = EE_DEVKIT_RAM_BYTES;
    let layout = EeMemoryLayout::from_detected_ram(
        bss_end,
        bss_end,
        stack_size,
        total_128,
        total_128 - 4096,
    );

    assert_eq!(layout.total_ram_bytes, 128 * 1024 * 1024);
    assert_eq!(EE_MAIN_RAM_BYTES, 32 * 1024 * 1024);
    // ~126 MB free rather than staying capped at ~31 MB!
    assert!(layout.ee_free_kb(0) > 128_000);
    assert_eq!(layout.stack_total_bytes(), stack_size);
}
