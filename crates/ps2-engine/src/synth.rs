//! Built-in zero-allocation 8-voice SPU2 PCM synthesizer (`SynthEngine`) auto-streamed via `rps2-audio.irx`.

use core::f32::consts::{PI, TAU};

use ps2_vu::trig::exp_neg_f32;

pub const SYNTH_SAMPLE_RATE: u32 = 24_000;
/// Default IOP prime threshold (~32 ms at 24 kHz 16-bit stereo). Strictly below `SYNTH_TARGET_QUEUE_BYTES`.
pub const SYNTH_PRIME_THRESHOLD: usize = 3_072;
/// Target IOP ring buffer fill (~85 ms at 24 kHz 16-bit stereo) — safely above `SYNTH_PRIME_THRESHOLD`.
pub const SYNTH_TARGET_QUEUE_BYTES: usize = 8_192;
#[cfg(target_arch = "mips")]
const MAX_PUMP_FRAMES: usize = 2048;
const MAX_VOICES: usize = 8;
const SIN_LUT_LEN: usize = 256;

/// Compile-time sine approximation matching `ps2_vu::trig::sin_f32` (`max error < 0.0011`),
/// living in `.rodata` instead of copying 1 KB per `SynthEngine` instance.
const fn const_sin_f32(mut x: f32) -> f32 {
    const B: f32 = 4.0 / PI;
    const C: f32 = -4.0 / (PI * PI);
    const P: f32 = 0.225;
    while x > PI {
        x -= TAU;
    }
    while x < -PI {
        x += TAU;
    }
    let ax = if x < 0.0 { -x } else { x };
    let y = B * x + C * x * ax;
    let ay = if y < 0.0 { -y } else { y };
    let v = P * (y * ay - y) + y;
    if v > 1.0 {
        1.0
    } else if v < -1.0 {
        -1.0
    } else {
        v
    }
}

const SIN_LUT: [f32; SIN_LUT_LEN] = {
    let mut lut = [0.0f32; SIN_LUT_LEN];
    let mut i = 0;
    while i < SIN_LUT_LEN {
        lut[i] = const_sin_f32((i as f32) * TAU / (SIN_LUT_LEN as f32));
        i += 1;
    }
    lut
};

#[cfg(target_arch = "mips")]
static SYNTH_PUMP_BUF: ps2_hal::critical::CriticalBorrowCell<[u8; MAX_PUMP_FRAMES * 4]> =
    ps2_hal::critical::CriticalBorrowCell::new([0u8; MAX_PUMP_FRAMES * 4]);

/// Built-in zero-asset sound effect presets for [`SynthEngine`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SynthPreset {
    Click,
    Jump,
    Coin,
    Hit,
    Confirm,
    PowerUp,
}

#[derive(Clone, Copy)]
struct Voice {
    active: bool,
    phase: f32,
    overtone_phase: f32,
    freq_hz: f32,
    slide_hz_per_sec: f32,
    amp: f32,
    decay: f32,
    pan: f32,
    bell_mix: f32,
}

impl Voice {
    const EMPTY: Self = Self {
        active: false,
        phase: 0.0,
        overtone_phase: 0.0,
        freq_hz: 440.0,
        slide_hz_per_sec: 0.0,
        amp: 0.0,
        decay: 8.0,
        pan: 0.0,
        bell_mix: 0.25,
    };
}

/// Polyphonic `#![no_std]` software mixer streaming directly to `rps2-audio.irx` (`AUDSRV`).
pub struct SynthEngine {
    ready: bool,
    stream_active: bool,
    format_dirty: bool,
    idle_tail_chunks: u8,
    muted: bool,
    master_volume: f32,
    drone_enabled: bool,
    drone_volume: f32,
    drone_freqs: [f32; 3],
    voices: [Voice; MAX_VOICES],
    pad_phases: [f32; 3],
    lfo_phase: f32,
}

#[inline]
fn sample_sin_lut_unit(phase_0_to_1: f32) -> f32 {
    let idx = ((phase_0_to_1 * (SIN_LUT_LEN as f32)) as usize) & (SIN_LUT_LEN - 1);
    SIN_LUT[idx]
}

impl SynthEngine {
    pub const fn new() -> Self {
        Self {
            ready: false,
            stream_active: false,
            format_dirty: false,
            idle_tail_chunks: 0,
            muted: false,
            master_volume: 0.85,
            drone_enabled: false,
            drone_volume: 0.12,
            drone_freqs: [146.83, 220.00, 329.63],
            voices: [Voice::EMPTY; MAX_VOICES],
            pad_phases: [0.0; 3],
            lfo_phase: 0.0,
        }
    }

    /// Loads `rom0:LIBSD` + embedded `rps2-audio.irx` once on PS2 MIPS hardware and binds `AUDSRV`.
    pub fn init_hardware(&mut self, audio_irx: Option<&'static [u8]>) -> bool {
        #[cfg(target_arch = "mips")]
        {
            use ps2_io::audsrv::hw::{
                audsrv_init, audsrv_set_format, audsrv_set_threshold, audsrv_set_volume,
            };
            use ps2_io::audsrv::AudsrvFmt;
            use ps2_io::iop::hw::{load_module_buffer, load_module_path};

            let Some(irx) = audio_irx else {
                return false;
            };
            let _ = load_module_path("rom0:LIBSD", "");
            if load_module_buffer(irx, "").is_err() {
                return false;
            }
            for _ in 0..8 {
                if audsrv_init().is_ok() {
                    if audsrv_set_format(AudsrvFmt {
                        freq: SYNTH_SAMPLE_RATE as i32,
                        bits: 16,
                        channels: 2,
                    })
                    .is_err()
                    {
                        return false;
                    }
                    let _ = audsrv_set_threshold(SYNTH_PRIME_THRESHOLD);
                    let _ = audsrv_set_volume(82);
                    self.ready = true;
                    self.format_dirty = false;
                    return true;
                }
            }
            false
        }
        #[cfg(not(target_arch = "mips"))]
        {
            self.ready = audio_irx.is_some();
            self.ready
        }
    }

    /// Suspends automatic synth PCM pumping so an external `AudioStream` can own `AUDSRV` cleanly.
    #[inline]
    pub fn suspend_stream(&mut self) {
        self.stream_active = false;
        self.format_dirty = true;
    }

    /// Resumes automatic synth PCM pumping after an external `AudioStream` stops (re-applies format on next pump).
    #[inline]
    pub fn resume_stream(&mut self) {
        if self.ready {
            self.format_dirty = true;
            if self.drone_enabled || self.voices.iter().any(|v| v.active) {
                self.stream_active = true;
                self.idle_tail_chunks = 6;
            }
        }
    }

    #[inline]
    pub const fn is_stream_active(&self) -> bool {
        self.stream_active
    }

    #[inline]
    pub const fn is_ready(&self) -> bool {
        self.ready
    }

    #[inline]
    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    #[inline]
    pub const fn is_muted(&self) -> bool {
        self.muted
    }

    #[inline]
    pub fn set_master_volume(&mut self, volume: f32) {
        self.master_volume = volume.clamp(0.0, 1.0);
    }

    #[inline]
    pub fn set_ambient_drone(&mut self, enabled: bool, volume: f32) {
        self.drone_enabled = enabled;
        self.drone_volume = if volume.is_finite() {
            volume.clamp(0.0, 0.6)
        } else {
            0.0
        };
        if enabled && self.ready {
            self.stream_active = true;
            self.idle_tail_chunks = 6;
        }
    }

    /// Sets the 3-note chord (Hz) played by the ambient drone pad.
    #[inline]
    pub fn set_drone_chord(&mut self, freqs_hz: [f32; 3]) {
        for (dst, &hz) in self.drone_freqs.iter_mut().zip(freqs_hz.iter()) {
            if hz.is_finite() {
                *dst = hz.clamp(30.0, 4_000.0);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_voice(
        &mut self,
        freq_hz: f32,
        slide_hz_per_sec: f32,
        amp: f32,
        decay: f32,
        pan: f32,
        bell_mix: f32,
    ) {
        if !freq_hz.is_finite()
            || !slide_hz_per_sec.is_finite()
            || !amp.is_finite()
            || !decay.is_finite()
            || !pan.is_finite()
            || !bell_mix.is_finite()
        {
            return;
        }
        let clamped_amp = amp.clamp(0.0, 1.0);
        if clamped_amp < 0.002 {
            return;
        }
        let mut target = 0usize;
        let mut lowest = f32::MAX;
        for (i, v) in self.voices.iter().enumerate() {
            if !v.active {
                target = i;
                break;
            }
            if v.amp < lowest {
                lowest = v.amp;
                target = i;
            }
        }
        self.voices[target] = Voice {
            active: true,
            phase: 0.0,
            overtone_phase: 0.0,
            freq_hz: freq_hz.clamp(40.0, 8_000.0),
            slide_hz_per_sec: slide_hz_per_sec.clamp(-20_000.0, 20_000.0),
            amp: clamped_amp,
            decay: decay.clamp(0.5, 200.0),
            pan: pan.clamp(-1.0, 1.0),
            bell_mix: bell_mix.clamp(0.0, 0.8),
        };
        if self.ready {
            self.stream_active = true;
            self.idle_tail_chunks = 6;
        }
    }

    pub fn play_tone(&mut self, freq_hz: f32, duration_secs: f32, volume: f32, pan: f32) {
        let decay = 4.6 / duration_secs.max(0.03);
        self.spawn_voice(freq_hz, 0.0, volume * 0.4, decay, pan, 0.25);
    }

    pub fn play_preset(&mut self, preset: SynthPreset) {
        match preset {
            SynthPreset::Click => self.spawn_voice(880.0, 0.0, 0.25, 14.0, 0.0, 0.35),
            SynthPreset::Jump => self.spawn_voice(320.0, 720.0, 0.28, 8.5, 0.0, 0.20),
            SynthPreset::Coin => {
                self.spawn_voice(987.77, 0.0, 0.24, 9.0, -0.2, 0.40);
                self.spawn_voice(1318.51, 0.0, 0.22, 6.5, 0.2, 0.45);
            }
            SynthPreset::Hit => self.spawn_voice(170.0, -280.0, 0.35, 12.0, 0.0, 0.15),
            SynthPreset::Confirm => {
                self.spawn_voice(587.33, 0.0, 0.22, 7.5, -0.25, 0.35);
                self.spawn_voice(880.0, 0.0, 0.22, 5.5, 0.25, 0.40);
            }
            SynthPreset::PowerUp => {
                self.spawn_voice(523.25, 420.0, 0.22, 4.5, -0.35, 0.45);
                self.spawn_voice(783.99, 520.0, 0.20, 4.0, 0.35, 0.50);
            }
        }
    }

    /// Synthesizes `frames` 16-bit LE stereo samples (`frames * 4` bytes) into `out`.
    pub fn synthesize_chunk(&mut self, out: &mut [u8], frames: usize) {
        let count = frames.min(out.len() / 4);
        if count == 0 {
            return;
        }
        let gain = if self.muted { 0.0 } else { self.master_volume };
        let drone_gain = if self.drone_enabled {
            self.drone_volume * gain
        } else {
            0.0
        };
        let has_drone = drone_gain > 0.0001;

        // Collect indices & hoist constant per-voice parameters outside the sample loop.
        let inv_sr = 1.0 / (SYNTH_SAMPLE_RATE as f32);
        let max_overtone_freq = (SYNTH_SAMPLE_RATE as f32) * (0.48 / 2.01);
        let mut active_ids = [0u8; MAX_VOICES];
        let mut pan_l = [0.0f32; MAX_VOICES];
        let mut pan_r = [0.0f32; MAX_VOICES];
        let mut decay_mul = [0.0f32; MAX_VOICES];
        let mut slide_step = [0.0f32; MAX_VOICES];
        let mut n_active = 0usize;
        if gain > 0.0001 {
            for (i, v) in self.voices.iter().enumerate() {
                if v.active {
                    active_ids[n_active] = i as u8;
                    pan_l[n_active] = (1.0 - v.pan) * 0.5 * gain;
                    pan_r[n_active] = (1.0 + v.pan) * 0.5 * gain;
                    decay_mul[n_active] = 1.0 - v.decay * inv_sr;
                    slide_step[n_active] = v.slide_hz_per_sec * inv_sr;
                    n_active += 1;
                }
            }
        } else {
            // Still advance envelopes exponentially while muted so one-shot SFX match unmuted decay.
            let elapsed_secs = (count as f32) * inv_sr;
            for v in self.voices.iter_mut() {
                if v.active {
                    v.amp *= exp_neg_f32(v.decay * elapsed_secs);
                    if !v.amp.is_finite() || v.amp < 0.002 {
                        v.active = false;
                    }
                }
            }
            out[..count * 4].fill(0);
            return;
        }

        if !has_drone && n_active == 0 {
            out[..count * 4].fill(0);
            return;
        }

        let pad_step0 = self.drone_freqs[0] * inv_sr;
        let pad_step1 = self.drone_freqs[1] * inv_sr;
        let pad_step2 = self.drone_freqs[2] * inv_sr;
        let lfo_step = 0.28 * inv_sr;
        let voices = &mut self.voices;
        let pad_phases = &mut self.pad_phases;
        let mut lfo_phase = self.lfo_phase;

        for f in 0..count {
            let mut mix_l = 0.0f32;
            let mut mix_r = 0.0f32;
            if has_drone {
                lfo_phase += lfo_step;
                if lfo_phase >= 1.0 {
                    lfo_phase -= 1.0;
                }
                let shimmer = 0.65 + 0.35 * sample_sin_lut_unit(lfo_phase);

                pad_phases[0] += pad_step0;
                if pad_phases[0] >= 1.0 {
                    pad_phases[0] -= 1.0;
                }
                pad_phases[1] += pad_step1;
                if pad_phases[1] >= 1.0 {
                    pad_phases[1] -= 1.0;
                }
                pad_phases[2] += pad_step2;
                if pad_phases[2] >= 1.0 {
                    pad_phases[2] -= 1.0;
                }
                let p0 = sample_sin_lut_unit(pad_phases[0]);
                let p1 = sample_sin_lut_unit(pad_phases[1]);
                let p2 = sample_sin_lut_unit(pad_phases[2]);
                let d = (p0 * 0.5 + p1 * 0.32 + p2 * 0.18) * drone_gain * shimmer;
                let spread = 0.1 * p2;
                mix_l += d * (1.0 + spread);
                mix_r += d * (1.0 - spread);
            }

            for k in 0..n_active {
                let v = &mut voices[active_ids[k] as usize];
                if !v.active {
                    continue;
                }
                let s_step = slide_step[k];
                if s_step != 0.0 {
                    v.freq_hz = (v.freq_hz + s_step).clamp(40.0, 9_000.0);
                }
                let phase_inc = v.freq_hz * inv_sr;
                v.phase += phase_inc;
                if v.phase >= 1.0 {
                    v.phase -= 1.0;
                }
                let overtone = if v.bell_mix > 0.001 && v.freq_hz < max_overtone_freq {
                    v.overtone_phase += phase_inc * 2.01;
                    if v.overtone_phase >= 1.0 {
                        v.overtone_phase -= 1.0;
                    }
                    v.bell_mix * sample_sin_lut_unit(v.overtone_phase)
                } else {
                    0.0
                };
                let s = (sample_sin_lut_unit(v.phase) + overtone) * v.amp;
                mix_l += s * pan_l[k];
                mix_r += s * pan_r[k];
                v.amp *= decay_mul[k];
                if v.amp < 0.002 {
                    v.active = false;
                }
            }

            let l16 = (mix_l.clamp(-0.95, 0.95) * 32000.0) as i16;
            let r16 = (mix_r.clamp(-0.95, 0.95) * 32000.0) as i16;
            let off = f * 4;
            out[off..off + 2].copy_from_slice(&l16.to_le_bytes());
            out[off + 2..off + 4].copy_from_slice(&r16.to_le_bytes());
        }
        self.lfo_phase = lfo_phase;
    }

    /// Tops up the IOP `AUDSRV` ring buffer automatically once per frame when hardware audio is active.
    pub fn pump_stream(&mut self) {
        if !self.ready || !self.stream_active {
            return;
        }
        let any_sound = self.drone_enabled || self.voices.iter().any(|v| v.active);
        if !any_sound && self.idle_tail_chunks == 0 {
            return;
        }
        #[cfg(target_arch = "mips")]
        {
            use ps2_io::audsrv::hw::{
                audsrv_play_audio, audsrv_queued, audsrv_set_format, audsrv_set_threshold,
            };
            use ps2_io::audsrv::AudsrvFmt;

            if self.format_dirty {
                if audsrv_set_format(AudsrvFmt {
                    freq: SYNTH_SAMPLE_RATE as i32,
                    bits: 16,
                    channels: 2,
                })
                .is_err()
                {
                    return;
                }
                let _ = audsrv_set_threshold(SYNTH_PRIME_THRESHOLD);
                self.format_dirty = false;
            }
            let queued = audsrv_queued().unwrap_or(SYNTH_TARGET_QUEUE_BYTES);
            if queued >= SYNTH_TARGET_QUEUE_BYTES {
                return;
            }
            // Coalesce the entire deficit into a single `audsrv_play_audio` SIFRPC call using a
            // static `.bss` buffer (keeps 8 KB/frame off the 256 KB EE stack).
            let deficit_frames = ((SYNTH_TARGET_QUEUE_BYTES - queued) / 4).min(MAX_PUMP_FRAMES);
            if deficit_frames >= 64 {
                SYNTH_PUMP_BUF.try_with(|buf| {
                    self.synthesize_chunk(buf, deficit_frames);
                    let _ = audsrv_play_audio(&buf[..deficit_frames * 4]);
                });
                if any_sound {
                    self.idle_tail_chunks = 6;
                } else {
                    self.idle_tail_chunks = self.idle_tail_chunks.saturating_sub(1);
                }
            }
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let mut buf = [0u8; 64];
            self.synthesize_chunk(&mut buf, 16);
            if any_sound {
                self.idle_tail_chunks = 6;
            } else {
                self.idle_tail_chunks = self.idle_tail_chunks.saturating_sub(1);
            }
        }
    }
}

impl Default for SynthEngine {
    fn default() -> Self {
        Self::new()
    }
}
