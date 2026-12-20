//! Extended EE hardware timer channels (T0/T1/T2) and independent stopwatches (`HwTimer`).
//!
//! `T3` (`0x1000_1800`) is intentionally excluded because the EE BIOS kernel reserves it for
//! internal alarms (`INTTC_TIM3` in `ps2sdk/ee/kernel/include/kernel.h`).

use crate::timer::{
    encode_timer_mode, TimerClock, TimerModeConfig, T0_COMP, T0_COUNT, T0_HOLD, T0_MODE,
};

pub const T1_BASE: usize = 0x1000_0800;
pub const T1_COUNT: usize = T1_BASE;
pub const T1_MODE: usize = T1_BASE + 0x10;
pub const T1_COMP: usize = T1_BASE + 0x20;
pub const T1_HOLD: usize = T1_BASE + 0x30;

pub const T2_BASE: usize = 0x1000_1000;
pub const T2_COUNT: usize = T2_BASE;
pub const T2_MODE: usize = T2_BASE + 0x10;
pub const T2_COMP: usize = T2_BASE + 0x20;
/// `T2` (and `T3`) do not have a `Tn_HOLD` hardware register on PlayStation 2 EE.
pub const T2_HOLD: Option<usize> = None;

/// EE free hardware timer channels available to user code.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerChannel {
    Timer0 = 0,
    Timer1 = 1,
    Timer2 = 2,
}

impl TimerChannel {
    #[inline]
    pub const fn base_addr(self) -> usize {
        match self {
            Self::Timer0 => T0_COUNT,
            Self::Timer1 => T1_BASE,
            Self::Timer2 => T2_BASE,
        }
    }

    #[inline]
    pub const fn count_addr(self) -> usize {
        self.base_addr()
    }

    #[inline]
    pub const fn mode_addr(self) -> usize {
        self.base_addr() + 0x10
    }

    #[inline]
    pub const fn comp_addr(self) -> usize {
        self.base_addr() + 0x20
    }

    #[inline]
    pub const fn hold_addr(self) -> Option<usize> {
        match self {
            Self::Timer0 => Some(T0_HOLD),
            Self::Timer1 => Some(T1_HOLD),
            Self::Timer2 => T2_HOLD,
        }
    }
}

/// Initializes a hardware timer channel in continuous free-running counting mode (0..=0xFFFF wrap).
pub fn init_channel_free_running(channel: TimerChannel, clock: TimerClock) {
    let mode_bits = encode_timer_mode(TimerModeConfig {
        clock,
        zero_return: false,
        count_enable: true,
        compare_irq: false,
        overflow_irq: false,
    });
    #[cfg(target_arch = "mips")]
    unsafe {
        crate::mmio::write_u32(channel.mode_addr(), 0);
        crate::mmio::write_u32(channel.count_addr(), 0);
        crate::mmio::write_u32(channel.mode_addr(), u32::from(mode_bits));
    }
    #[cfg(not(target_arch = "mips"))]
    let _ = (channel, mode_bits);
}

/// Reads the raw 16-bit counter register of a timer channel (returns `0` on host builds).
#[inline]
pub fn read_channel_counter16(channel: TimerChannel) -> u16 {
    #[cfg(target_arch = "mips")]
    {
        (unsafe { crate::mmio::read_u32(channel.count_addr()) } & 0xFFFF) as u16
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = channel;
        0
    }
}

/// Independent, wrap-safe stopwatch backed by a 16-bit EE hardware counter or host test samples.
#[derive(Clone, Copy, Debug)]
pub struct HwTimer {
    channel: TimerChannel,
    clock: TimerClock,
    playing: bool,
    has_anchor: bool,
    last_raw16: u16,
    elapsed_ticks: u64,
}

impl HwTimer {
    /// Creates a running timer backed by `Timer2` (which avoids BIOS alarms on `Timer3`) at `clock`.
    pub const fn new(clock: TimerClock) -> Self {
        Self::with_channel(TimerChannel::Timer2, clock)
    }

    /// Creates a paused timer backed by `Timer2`.
    pub const fn start_paused(clock: TimerClock) -> Self {
        let mut t = Self::with_channel(TimerChannel::Timer2, clock);
        t.playing = false;
        t
    }

    /// Creates a running timer bound to an explicit EE hardware channel.
    pub const fn with_channel(channel: TimerChannel, clock: TimerClock) -> Self {
        Self {
            channel,
            clock,
            playing: true,
            has_anchor: false,
            last_raw16: 0,
            elapsed_ticks: 0,
        }
    }

    /// Configures and starts the underlying hardware timer channel cleanly.
    pub fn init_hardware(&mut self) {
        init_channel_free_running(self.channel, self.clock);
        let raw = read_channel_counter16(self.channel);
        self.last_raw16 = raw;
        self.has_anchor = true;
    }

    #[inline]
    pub const fn channel(&self) -> TimerChannel {
        self.channel
    }

    #[inline]
    pub const fn clock(&self) -> TimerClock {
        self.clock
    }

    #[inline]
    pub const fn playing(&self) -> bool {
        self.playing
    }

    /// Freezes elapsed accumulation until [`Self::resume`] is called.
    pub fn pause(&mut self) {
        self.poll();
        self.playing = false;
        self.has_anchor = false;
    }

    /// Resumes elapsed accumulation from the current hardware counter reading without a jump.
    pub fn resume(&mut self) {
        if !self.playing {
            self.playing = true;
            #[cfg(target_arch = "mips")]
            {
                self.last_raw16 = read_channel_counter16(self.channel);
                self.has_anchor = true;
            }
            #[cfg(not(target_arch = "mips"))]
            {
                self.has_anchor = false;
            }
        }
    }

    /// Resets accumulated elapsed ticks back to `0` and re-anchors to the hardware counter.
    pub fn reset(&mut self) {
        self.elapsed_ticks = 0;
        #[cfg(target_arch = "mips")]
        {
            self.last_raw16 = read_channel_counter16(self.channel);
            self.has_anchor = true;
        }
        #[cfg(not(target_arch = "mips"))]
        {
            self.has_anchor = false;
        }
    }

    /// Sets accumulated ticks directly (useful for timeline seeking or deterministic tests).
    #[inline]
    pub fn set_ticks(&mut self, ticks: u64) {
        self.elapsed_ticks = ticks;
    }

    /// Samples the hardware 16-bit counter register on PS2 MIPS hardware.
    #[inline]
    pub fn poll(&mut self) {
        #[cfg(target_arch = "mips")]
        {
            let raw = read_channel_counter16(self.channel);
            self.feed_counter16(raw);
        }
    }

    /// Feeds a 16-bit counter sample, handling `0xFFFF -> 0x0000` wraparound losslessly.
    pub fn feed_counter16(&mut self, raw: u16) {
        if !self.playing {
            self.last_raw16 = raw;
            self.has_anchor = false;
            return;
        }
        if !self.has_anchor {
            self.last_raw16 = raw;
            self.has_anchor = true;
            return;
        }
        let delta = raw.wrapping_sub(self.last_raw16);
        self.last_raw16 = raw;
        self.elapsed_ticks = self.elapsed_ticks.saturating_add(u64::from(delta));
    }

    #[inline]
    pub const fn ticks(&self) -> u64 {
        self.elapsed_ticks
    }

    #[inline]
    pub const fn micros(&self) -> u64 {
        let freq_hz: u64 = match self.clock {
            TimerClock::BusClk => crate::timer::EE_BUSCLK_HZ as u64,
            TimerClock::BusClkDiv16 => (crate::timer::EE_BUSCLK_HZ / 16) as u64,
            TimerClock::BusClkDiv256 => (crate::timer::EE_BUSCLK_HZ / 256) as u64,
            TimerClock::HBlank => 15_734,
        };
        let secs = self.elapsed_ticks / freq_hz;
        let rem = self.elapsed_ticks % freq_hz;
        // `rem < freq_hz <= 147_456_000`, so `rem * 1_000_000 <= 1.47e14 << u64::MAX` (zero drift, zero overflow).
        secs.saturating_mul(1_000_000)
            .saturating_add((rem * 1_000_000) / freq_hz)
    }

    #[inline]
    pub fn millis(&self) -> f32 {
        (self.micros() as f32) * 0.001
    }

    #[inline]
    pub fn secs(&self) -> f32 {
        (self.micros() as f32) * 1.0e-6
    }
}

/// Ensures unused `T0_COMP` warning doesn't fire when compiling without MIPS target.
const _: usize = T0_COMP;
const _: usize = T0_MODE;
