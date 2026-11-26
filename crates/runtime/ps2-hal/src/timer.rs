//! Emotion Engine 16-bit hardware timers (`T0`..`T3`) for cycle/microsecond profiling.
//! Verified against `ps2tek`: `BUSCLK = 147.456 MHz`.

pub const EE_BUSCLK_HZ: u32 = 147_456_000;
/// Timer 0 clock rate in ticks/sec under `TimerClock::BusClkDiv256` (`576_000 Hz`).
pub const TIMER0_HZ_DIV256: f32 = (EE_BUSCLK_HZ / 256) as f32;

/// Computes wrap-safe 16-bit elapsed hardware timer ticks between `start` and `end`.
#[inline]
pub const fn elapsed_ticks(start: u16, end: u16) -> u16 {
    end.wrapping_sub(start)
}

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

    pub use super::elapsed_ticks;
}

/// Real-time frame timing & FPS telemetry computed from EE hardware `Timer0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FpsSnapshot {
    pub fps: f32,
    pub frame_time_ms: f32,
    pub delta_secs: f32,
    pub ee_cpu_percent: f32,
    pub frame_count: u64,
}

impl Default for FpsSnapshot {
    fn default() -> Self {
        Self {
            fps: 60.0,
            frame_time_ms: 1000.0 / 60.0,
            delta_secs: 1.0 / 60.0,
            ee_cpu_percent: 0.0,
            frame_count: 0,
        }
    }
}

/// Stateful EMA-smoothed FPS & EE CPU profiler backed by EE `Timer0` (`BusClkDiv256`).
#[derive(Clone, Copy, Debug)]
pub struct FpsCounter {
    last_frame_tick: u16,
    work_start_tick: u16,
    last_work_ticks: u16,
    has_work_sample: bool,
    snapshot: FpsSnapshot,
}

impl FpsCounter {
    const EMA_ALPHA: f32 = 0.1;
    const MAX_GAMEPLAY_DT: f32 = 0.1;

    /// Creates a counter seeded at `start_ticks`.
    pub const fn new_with_ticks(start_ticks: u16) -> Self {
        Self {
            last_frame_tick: start_ticks,
            work_start_tick: start_ticks,
            last_work_ticks: 0,
            has_work_sample: false,
            snapshot: FpsSnapshot {
                fps: 60.0,
                frame_time_ms: 1000.0 / 60.0,
                delta_secs: 1.0 / 60.0,
                ee_cpu_percent: 0.0,
                frame_count: 0,
            },
        }
    }

    /// Starts hardware `Timer0` in `BusClkDiv256` mode on PS2 hardware (or zeros on host).
    pub fn start_hardware() -> Self {
        #[cfg(target_arch = "mips")]
        {
            hw::start_timer0(TimerClock::BusClkDiv256);
            Self::new_with_ticks(hw::read_timer0())
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Self::new_with_ticks(0)
        }
    }

    /// Resets anchor tick without wiping accumulated `frame_count`.
    #[inline]
    pub fn reset(&mut self, start_ticks: u16) {
        self.last_frame_tick = start_ticks;
        self.work_start_tick = start_ticks;
        self.has_work_sample = false;
    }

    /// Marks start of active EE frame work (before `wait_vsync`).
    #[inline]
    pub fn begin_work_with_ticks(&mut self, now_ticks: u16) {
        self.work_start_tick = now_ticks;
        self.has_work_sample = false;
    }

    /// Marks end of active EE frame work right before `wait_vsync`.
    #[inline]
    pub fn end_work_with_ticks(&mut self, now_ticks: u16) {
        self.last_work_ticks = elapsed_ticks(self.work_start_tick, now_ticks);
        self.has_work_sample = true;
    }

    /// Marks start of active EE frame work on live hardware.
    #[inline]
    pub fn begin_work(&mut self) {
        self.begin_work_with_ticks(read_timer0_portable());
    }

    /// Marks end of active EE frame work on live hardware (prior to `wait_vsync`).
    #[inline]
    pub fn end_work(&mut self) {
        self.end_work_with_ticks(read_timer0_portable());
    }

    /// Updates FPS, frame time, clamped gameplay `dt`, and `ee_cpu_percent` from `now_ticks`.
    pub fn end_frame_with_ticks(&mut self, now_ticks: u16, target_hz: f32) -> FpsSnapshot {
        let safe_hz = if target_hz > 1.0 { target_hz } else { 60.0 };
        let frame_ticks = elapsed_ticks(self.last_frame_tick, now_ticks);
        self.last_frame_tick = now_ticks;

        let raw_secs = if frame_ticks == 0 {
            1.0 / safe_hz
        } else {
            (frame_ticks as f32) / TIMER0_HZ_DIV256
        };
        let instant_ms = raw_secs * 1000.0;

        let prev_ms = self.snapshot.frame_time_ms;
        let smoothed_ms = if self.snapshot.frame_count == 0 {
            instant_ms
        } else {
            prev_ms + (instant_ms - prev_ms) * Self::EMA_ALPHA
        };
        let fps = if smoothed_ms > 0.001 {
            1000.0 / smoothed_ms
        } else {
            safe_hz
        };

        let work_ticks = if self.has_work_sample {
            self.last_work_ticks
        } else {
            frame_ticks
        };
        self.has_work_sample = false;

        let budget_ticks = TIMER0_HZ_DIV256 / safe_hz;
        let instant_cpu = ((work_ticks as f32) / budget_ticks) * 100.0;
        let clamped_cpu = instant_cpu.clamp(0.0, 999.9);
        let smoothed_cpu = if self.snapshot.frame_count == 0 {
            clamped_cpu
        } else {
            self.snapshot.ee_cpu_percent
                + (clamped_cpu - self.snapshot.ee_cpu_percent) * Self::EMA_ALPHA
        };

        self.snapshot = FpsSnapshot {
            fps,
            frame_time_ms: smoothed_ms,
            delta_secs: raw_secs.min(Self::MAX_GAMEPLAY_DT),
            ee_cpu_percent: smoothed_cpu,
            frame_count: self.snapshot.frame_count.saturating_add(1),
        };
        self.snapshot
    }

    /// Updates FPS telemetry using live hardware `Timer0` (`BusClkDiv256`).
    #[inline]
    pub fn end_frame(&mut self, target_hz: f32) -> FpsSnapshot {
        self.end_frame_with_ticks(read_timer0_portable(), target_hz)
    }

    /// Returns the latest measured FPS snapshot.
    #[inline]
    pub const fn snapshot(&self) -> FpsSnapshot {
        self.snapshot
    }
}

#[inline]
fn read_timer0_portable() -> u16 {
    #[cfg(target_arch = "mips")]
    {
        hw::read_timer0()
    }
    #[cfg(not(target_arch = "mips"))]
    {
        0
    }
}
