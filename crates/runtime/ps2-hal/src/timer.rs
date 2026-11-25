//! Emotion Engine 16-bit hardware timers (`T0`..`T3`) for cycle/microsecond profiling.
//! Verified against `ps2tek`: `BUSCLK = 147.456 MHz`.

pub const EE_BUSCLK_HZ: u32 = 147_456_000;

pub const T0_COUNT: usize = 0x1000_0000;
pub const T0_MODE: usize = 0x1000_0010;
pub const T0_COMP: usize = 0x1000_0020;
pub const T0_HOLD: usize = 0x1000_0030;

/// Clock prescaler options for `Tn_MODE.CLKS` (bits 0..1).
#[repr(u16)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerClock {
    BusClk = 0,
    BusClkDiv16 = 1,
    BusClkDiv256 = 2,
    HBlank = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerModeConfig {
    pub clock: TimerClock,
    pub zero_return: bool,
    pub count_enable: bool,
    pub compare_irq: bool,
    pub overflow_irq: bool,
}

/// Encodes `Tn_MODE` control bits (`CLKS[0..1] | ZRET[6] | CUE[7] | CMPE[8] | OVFE[9]`).
#[inline]
pub const fn encode_timer_mode(cfg: TimerModeConfig) -> u16 {
    (cfg.clock as u16)
        | ((cfg.zero_return as u16) << 6)
        | ((cfg.count_enable as u16) << 7)
        | ((cfg.compare_irq as u16) << 8)
        | ((cfg.overflow_irq as u16) << 9)
}

/// Converts hardware timer ticks into microseconds for `BUSCLK`-derived clocks.
#[inline]
pub const fn ticks_to_microseconds(ticks: u32, clock: TimerClock) -> u64 {
    let divisor: u64 = match clock {
        TimerClock::BusClk => 1,
        TimerClock::BusClkDiv16 => 16,
        TimerClock::BusClkDiv256 => 256,
        // HBlank (~15.734 kHz NTSC) is line-based rather than BUSCLK-derived.
        TimerClock::HBlank => return (ticks as u64) * 63_556 / 1_000,
    };
    let freq_hz = (EE_BUSCLK_HZ as u64) / divisor;
    ((ticks as u64) * 1_000_000) / freq_hz
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use super::*;
    use crate::mmio;

    /// Resets and starts EE Timer 0 in free-running mode with the chosen prescaler.
    pub fn start_timer0(clock: TimerClock) {
        let mode = encode_timer_mode(TimerModeConfig {
            clock,
            zero_return: false,
            count_enable: true,
            compare_irq: false,
            overflow_irq: false,
        });
        unsafe {
            mmio::write_u32(T0_MODE, 0);
            mmio::write_u32(T0_COUNT, 0);
            mmio::write_u32(T0_MODE, mode as u32);
        }
    }

    /// Reads the current 16-bit counter of Timer 0.
    #[inline]
    pub fn read_timer0() -> u16 {
        unsafe { (mmio::read_u32(T0_COUNT) & 0xFFFF) as u16 }
    }

    /// Computes wrap-safe elapsed ticks between `start` and `end`.
    #[inline]
    pub const fn elapsed_ticks(start: u16, end: u16) -> u16 {
        end.wrapping_sub(start)
    }
}
