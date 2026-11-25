use ps2_hal::critical::without_interrupts;
use ps2_hal::timer::{
    encode_timer_mode, ticks_to_microseconds, TimerClock, TimerModeConfig, EE_BUSCLK_HZ, T0_COUNT,
    T0_MODE,
};

#[test]
fn timer0_addresses_and_mode_bitfields_match_ps2tek() {
    assert_eq!(T0_COUNT, 0x1000_0000);
    assert_eq!(T0_MODE, 0x1000_0010);
    assert_eq!(EE_BUSCLK_HZ, 147_456_000);

    // BUSCLK/256 (CLKS=2), ZRET=1 (bit 6), CUE=1 (bit 7), CMPE=1 (bit 8)
    let cfg = TimerModeConfig {
        clock: TimerClock::BusClkDiv256,
        zero_return: true,
        count_enable: true,
        compare_irq: true,
        overflow_irq: false,
    };
    assert_eq!(encode_timer_mode(cfg), 2 | (1 << 6) | (1 << 7) | (1 << 8));

    // At BUSCLK/256 (576,000 Hz), 576 ticks == exactly 1,000 microseconds (1 ms)!
    assert_eq!(ticks_to_microseconds(576, TimerClock::BusClkDiv256), 1_000);
    // At BUSCLK/16 (9,216,000 Hz), 9216 ticks == 1,000 microseconds!
    assert_eq!(ticks_to_microseconds(9_216, TimerClock::BusClkDiv16), 1_000);
}

#[test]
fn critical_section_executes_closure_and_returns_value() {
    let mut counter = 10u32;
    let out = without_interrupts(|| {
        counter += 5;
        counter * 2
    });
    assert_eq!(out, 30);
    assert_eq!(counter, 15);
}
