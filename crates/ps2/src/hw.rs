//! Safe, typed deep PlayStation 2 hardware access (`ps2::hw::{gs, cpu, timer, memory, spu2}`).

/// Graphics Synthesizer (`GS`) low-level CRTC, dithering, and VRAM controls.
pub mod gs {
    use ps2_formats::Rgba32;
    use ps2_gs::vram::VramUsage;
    use ps2_hal::gs_priv::GsCrtcTiming;

    use crate::rt;

    #[inline]
    pub fn set_dither(enabled: bool) {
        rt::with_app(|app| app.set_dither(enabled));
    }

    #[inline]
    pub fn set_bgcolor(color: Rgba32) {
        #[cfg(target_arch = "mips")]
        ps2_hal::gs_priv::hw::set_bgcolor(color);
        #[cfg(not(target_arch = "mips"))]
        let _ = color;
    }

    #[inline]
    pub fn crtc_timing(flicker_filter: bool) -> GsCrtcTiming {
        rt::with_app(|app| app.resolution().crtc_timing(flicker_filter))
    }

    #[inline]
    pub fn vram_usage() -> VramUsage {
        rt::with_app(|app| app.vram_mut().usage())
    }
}

/// Emotion Engine (`EE` R5900) CPU cycle counter, cache, and hardware info.
pub mod cpu {
    use ps2_hal::system::{cpu_info, read_cop0_count, EeCpuInfo};

    #[inline]
    pub fn cop0_count() -> u32 {
        read_cop0_count()
    }

    #[inline]
    pub fn ee_info() -> EeCpuInfo {
        cpu_info()
    }

    #[inline]
    pub fn flush_dcache() {
        #[cfg(target_arch = "mips")]
        ps2_hal::syscall::flush_cache(ps2_hal::syscall::CacheOp::WritebackDcache);
    }
}

/// Emotion Engine hardware timers (`Timer1` / `Timer2`, never touching BIOS-reserved `Timer3`).
pub mod timer {
    use ps2_hal::timer::{ticks_to_microseconds, TimerClock};
    use ps2_hal::timer_ext::{init_channel_free_running, read_channel_counter16, TimerChannel};

    #[inline]
    pub fn start_t1(clock: TimerClock) {
        init_channel_free_running(TimerChannel::Timer1, clock);
    }

    #[inline]
    pub fn read_t1_raw() -> u16 {
        read_channel_counter16(TimerChannel::Timer1)
    }

    #[inline]
    pub fn start_t2(clock: TimerClock) {
        init_channel_free_running(TimerChannel::Timer2, clock);
    }

    #[inline]
    pub fn read_t2_raw() -> u16 {
        read_channel_counter16(TimerChannel::Timer2)
    }

    /// Measures execution time of `f` in microseconds using EE hardware `Timer1` (`BusClkDiv256`).
    pub fn scope_us(f: impl FnOnce()) -> u64 {
        init_channel_free_running(TimerChannel::Timer1, TimerClock::BusClkDiv256);
        let t0 = read_channel_counter16(TimerChannel::Timer1);
        f();
        let t1 = read_channel_counter16(TimerChannel::Timer1);
        let ticks = t1.wrapping_sub(t0) as u32;
        ticks_to_microseconds(ticks, TimerClock::BusClkDiv256)
    }
}

/// Emotion Engine RAM, Scratchpad, and GS VRAM layout telemetry.
pub mod memory {
    use ps2_gs::vram::VramUsage;
    use ps2_hal::mem::{EeMemoryLayout, EE_SCRATCHPAD_BYTES};

    use crate::rt;

    #[inline]
    pub fn ee_layout() -> EeMemoryLayout {
        EeMemoryLayout::current()
    }

    #[inline]
    pub fn vram_usage() -> VramUsage {
        rt::with_app(|app| app.vram_mut().usage())
    }

    #[inline]
    pub const fn scratchpad_total_bytes() -> usize {
        EE_SCRATCHPAD_BYTES
    }
}

/// SPU2 hardware sound RAM telemetry.
pub mod spu2 {
    use crate::rt;

    #[inline]
    pub fn free_bytes() -> u32 {
        rt::with_app(|app| app.spu2_mut().free_ram_bytes())
    }
}
