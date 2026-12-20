use ps2_hal::mem::{EeMemoryLayout, EE_MAIN_RAM_BYTES, EE_SCRATCHPAD_BYTES, EE_USER_RAM_BASE};
use ps2_hal::timer::{elapsed_ticks, FpsCounter};

#[test]
fn ee_memory_layout_computes_exact_free_and_used_bytes() {
    assert_eq!(EE_MAIN_RAM_BYTES, 32 * 1024 * 1024);
    assert_eq!(EE_SCRATCHPAD_BYTES, 16 * 1024);
    assert_eq!(EE_USER_RAM_BASE, 0x0010_0000);

    // Simula ELF com 512 KB estatico (.text/.data/.bss), heap ate stack_base e 16 KB em stack
    let bss_end = EE_USER_RAM_BASE + 512 * 1024;
    let heap_start = bss_end;
    let stack_top = 0x01FF_FF00usize;
    let stack_size = 0x0004_0000usize; // 256 KB (mesmo de ps2_ee.ld)
    let stack_base = stack_top - stack_size;
    let stack_ptr = stack_top - 16 * 1024;

    let layout = EeMemoryLayout::from_raw_bounds(bss_end, heap_start, stack_base, stack_top, stack_ptr);
    assert_eq!(layout.static_used_bytes(), 512 * 1024);
    assert_eq!(layout.stack_used_bytes(), 16 * 1024);
    assert_eq!(layout.stack_free_bytes(), stack_size - 16 * 1024);
    assert_eq!(layout.heap_total_bytes(), stack_base - heap_start);
    assert_eq!(layout.heap_free_bytes(64 * 1024), (stack_base - heap_start) - 64 * 1024);
    assert_eq!(
        layout.ee_free_bytes(64 * 1024),
        ((stack_base - heap_start) - 64 * 1024) + (stack_size - 16 * 1024)
    );
}

#[test]
fn ee_memory_layout_handles_stack_overflow_without_underflow() {
    let layout = EeMemoryLayout::from_raw_bounds(
        0x0020_0000,
        0x0020_0000,
        0x01FB_FF00,
        0x01FF_FF00,
        0x01FB_0000, // $sp abaixo de stack_base (overflow simulado)
    );
    assert_eq!(layout.stack_free_bytes(), 0);
    assert_eq!(layout.stack_used_bytes(), layout.stack_total_bytes());
    assert_eq!(layout.heap_free_bytes(usize::MAX), 0);
}

#[test]
fn fps_counter_handles_ntsc_pal_and_16bit_wrap() {
    assert_eq!(elapsed_ticks(65_000, 9_064), 9_600);

    // 576_000 Hz / 60 Hz = 9600 ticks por frame NTSC
    let mut fps = FpsCounter::new_with_ticks(1_000);
    fps.begin_work_with_ticks(1_000);
    fps.end_work_with_ticks(5_800); // 4800 ticks de CPU ativa = 50% do frame budget
    let snap1 = fps.end_frame_with_ticks(10_600, 60.0);

    assert!((snap1.frame_time_ms - 16.666_666).abs() < 0.05);
    assert!((snap1.fps - 60.0).abs() < 0.25);
    assert!((snap1.ee_cpu_percent - 50.0).abs() < 0.5);
    assert_eq!(snap1.frame_count, 1);

    // Proximo frame atravessando wrap de 16 bits (10_600 -> +9_600) e pausa longa clampada
    let wrapped_start = 65_000u16;
    fps.reset(wrapped_start);
    let snap_wrap = fps.end_frame_with_ticks(9_064, 60.0);
    assert!((snap_wrap.fps - 60.0).abs() < 0.25);

    // PAL 50 Hz = 11_520 ticks
    let mut pal = FpsCounter::new_with_ticks(0);
    let snap_pal = pal.end_frame_with_ticks(11_520, 50.0);
    assert!((snap_pal.frame_time_ms - 20.0).abs() < 0.05);
    assert!((snap_pal.fps - 50.0).abs() < 0.25);
}
