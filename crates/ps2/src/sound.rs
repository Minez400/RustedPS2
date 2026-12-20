//! High-level `Sound` API backed by IOP `AUDSRV` / SPU2 ADPCM & PCM streaming (`ps2::sound`).

pub use ps2_engine::adpcm_stream::{
    AdpcmChannelState, AdpcmError, AdpcmHeader, AdpcmStream, ADS_HEADER_SIZE, MAGIC_SSBD,
    MAGIC_SSHD,
};
pub use ps2_engine::audio::{AudioError, SoundBank, SoundHandle};
pub use ps2_engine::audio_stream::{AudioStream, WavError, WavHeader};
pub use crate::music::{Music, MusicError};
pub use ps2_io::audsrv::{
    pan_and_volume_gains, volume_to_spu2_gain, AudsrvAdpcm, AudsrvError, AudsrvFmt,
};

#[cfg(target_arch = "mips")]
pub use ps2_io::audsrv::hw as audsrv_hw;

#[cfg(target_arch = "mips")]
static NEXT_ADPCM_CH: ps2_hal::critical::CriticalCell<u8> = ps2_hal::critical::CriticalCell::new(0);

#[inline]
fn norm_vol_to_pct(volume_0_to_1: f32) -> i32 {
    if volume_0_to_1.is_finite() {
        (volume_0_to_1.clamp(0.0, 1.0) * 100.0 + 0.5) as i32
    } else {
        0
    }
}

#[inline]
fn norm_pan_to_pct(pan_neg1_to_1: f32) -> i32 {
    if pan_neg1_to_1.is_finite() {
        let scaled = pan_neg1_to_1.clamp(-1.0, 1.0) * 100.0;
        if scaled >= 0.0 {
            (scaled + 0.5) as i32
        } else {
            (scaled - 0.5) as i32
        }
    } else {
        0
    }
}

/// PlayStation 2 audio control namespace (`Sound::init`, `Sound::set_master_volume`, `Sound::feed_pcm`, `Sfx`, `Stream`).
pub struct Sound;

/// Hardware SPU2 ADPCM sound effect handle (`VAG` loaded via `AUDSRV`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sfx {
    id: u32,
    meta: AudsrvAdpcm,
}

impl Sfx {
    #[inline]
    pub const fn id(self) -> u32 {
        self.id
    }

    #[inline]
    pub const fn meta(self) -> AudsrvAdpcm {
        self.meta
    }

    /// Loads a cooked Sony `.vag` ADPCM sample into SPU2 hardware RAM via `AUDSRV`.
    #[cfg(target_arch = "mips")]
    pub fn load_vag_bytes(id: u32, vag_bytes: &[u8]) -> Result<Self, AudsrvError> {
        audsrv_hw::audsrv_init()?;
        let meta = audsrv_hw::audsrv_load_adpcm(vag_bytes, id)?;
        Ok(Self { id, meta })
    }

    /// Host stub for testing high-level SFX state cleanly.
    #[cfg(not(target_arch = "mips"))]
    pub fn load_vag_bytes(id: u32, vag_bytes: &[u8]) -> Result<Self, AudsrvError> {
        let info = ps2_io::spu2::parse_vag_header(vag_bytes)
            .map_err(|_| AudsrvError::CallFailed(-1))?;
        Ok(Self {
            id,
            meta: AudsrvAdpcm {
                pitch: i32::from(ps2_io::spu2::hz_to_spu2_pitch(info.sample_rate)),
                loop_mode: 0,
                channels: 1,
                buffer: id,
                size: vag_bytes.len() as i32,
            },
        })
    }

    /// Plays this ADPCM sample on `channel` (`0..24`, or `< 0` for pop-free automatic voice allocation)
    /// using raw integer `volume_0_to_100` (`0..=100`) and `pan` (`-100..=100`).
    ///
    /// For normalized `f32` units matching [`Synth`] and [`crate::prelude::play_sound_ex`], prefer
    /// [`Sfx::play_normalized`] or [`Sfx::play_on`].
    pub fn play(self, channel: i32, volume_0_to_100: i32, pan: i32) -> Result<(), AudsrvError> {
        #[cfg(target_arch = "mips")]
        {
            // Always resolve the hardware channel and program volume/pan BEFORE key-on so auto-channel
            // playback never pops with a stale channel's previous gain/pan settings.
            let target_ch = if channel >= 0 {
                channel.min(23)
            } else {
                NEXT_ADPCM_CH.with(|next| {
                    let ch = i32::from(*next % 24);
                    *next = next.wrapping_add(1) % 24;
                    ch
                })
            };
            audsrv_hw::audsrv_adpcm_set_volume_pan(target_ch, volume_0_to_100, pan)?;
            let _ = audsrv_hw::audsrv_ch_play_adpcm(target_ch, self.id)?;
            Ok(())
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (channel, volume_0_to_100, pan);
            Ok(())
        }
    }

    /// Plays this ADPCM sample on an auto-allocated voice using unified normalized units:
    /// `volume` in `0.0..=1.0`, `pan` in `-1.0..=1.0` (`-1.0` = left, `0.0` = center, `1.0` = right).
    #[inline]
    pub fn play_normalized(self, volume: f32, pan: f32) -> Result<(), AudsrvError> {
        self.play(-1, norm_vol_to_pct(volume), norm_pan_to_pct(pan))
    }

    /// Plays this ADPCM sample on an explicit SPU2 voice (`0..24`) using unified normalized units:
    /// `volume` in `0.0..=1.0`, `pan` in `-1.0..=1.0`.
    #[inline]
    pub fn play_on(self, channel: i32, volume: f32, pan: f32) -> Result<(), AudsrvError> {
        self.play(channel, norm_vol_to_pct(volume), norm_pan_to_pct(pan))
    }

    pub fn is_playing(self, channel: i32) -> bool {
        #[cfg(target_arch = "mips")]
        {
            audsrv_hw::audsrv_is_adpcm_playing(channel, self.id).unwrap_or(false)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = channel;
            false
        }
    }

    pub fn free(self) {
        #[cfg(target_arch = "mips")]
        {
            let _ = audsrv_hw::audsrv_free_adpcm(self.id);
        }
    }
}

pub type Stream<const CHUNK_BUF: usize = 4096> = AudioStream<CHUNK_BUF>;

impl Sound {
    #[cfg(target_arch = "mips")]
    pub fn init() -> Result<(), AudsrvError> {
        audsrv_hw::audsrv_init()
    }

    #[cfg(not(target_arch = "mips"))]
    pub fn init() -> Result<(), AudsrvError> {
        Ok(())
    }

    /// Sets master PCM stream volume in integer percent (`0..=100`).
    /// For normalized `0.0..=1.0` matching [`Synth::set_volume`], see [`Sound::set_master_volume`].
    pub fn set_volume(volume_0_to_100: i32) -> Result<(), AudsrvError> {
        #[cfg(target_arch = "mips")]
        {
            audsrv_hw::audsrv_set_volume(volume_0_to_100)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = volume_0_to_100;
            Ok(())
        }
    }

    /// Sets master PCM stream volume using unified normalized `0.0..=1.0` scale (matching [`Synth::set_volume`]).
    #[inline]
    pub fn set_master_volume(volume_0_to_1: f32) -> Result<(), AudsrvError> {
        Self::set_volume(norm_vol_to_pct(volume_0_to_1))
    }

    /// Streams raw 16-bit LE PCM bytes into the SPU2 AutoDMA ring buffer without exposing `audsrv_hw`.
    /// Returns the number of bytes accepted by the IOP audio ring buffer.
    pub fn feed_pcm(pcm: &[u8]) -> Result<usize, AudsrvError> {
        if pcm.is_empty() {
            return Ok(0);
        }
        #[cfg(target_arch = "mips")]
        {
            audsrv_hw::audsrv_play_audio(pcm)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Ok(pcm.len())
        }
    }

    /// Returns the number of PCM bytes currently queued in the IOP audio ring buffer.
    pub fn pcm_queued() -> usize {
        #[cfg(target_arch = "mips")]
        {
            audsrv_hw::audsrv_queued().unwrap_or(0)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            0
        }
    }

    /// Returns free PCM ring buffer capacity in bytes ready to accept via [`Sound::feed_pcm`].
    pub fn pcm_available() -> usize {
        #[cfg(target_arch = "mips")]
        {
            audsrv_hw::audsrv_available().unwrap_or(0)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            16_384
        }
    }

    pub fn set_stream_format(fmt: AudsrvFmt) -> Result<(), AudsrvError> {
        let _ = crate::rt::try_with_app(|app| app.synth.suspend_stream());
        #[cfg(target_arch = "mips")]
        {
            audsrv_hw::audsrv_set_format(fmt)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = fmt;
            Ok(())
        }
    }

    pub fn stop_stream() {
        #[cfg(target_arch = "mips")]
        {
            let _ = audsrv_hw::audsrv_stop_audio();
        }
        let _ = crate::rt::try_with_app(|app| app.synth.resume_stream());
    }
}

pub use ps2_engine::synth::SynthPreset;

/// Built-in zero-allocation SPU2 PCM synthesizer (`#[ps2::main(audio = true)]`).
pub struct Synth;

impl Synth {
    #[inline]
    pub fn is_ready() -> bool {
        crate::rt::with_app(|app| app.synth.is_ready())
    }

    #[inline]
    pub fn play(preset: SynthPreset) {
        crate::rt::with_app(|app| app.synth.play_preset(preset));
    }

    #[inline]
    pub fn play_tone(freq_hz: f32, duration_secs: f32, volume: f32, pan: f32) {
        crate::rt::with_app(|app| app.synth.play_tone(freq_hz, duration_secs, volume, pan));
    }

    /// Triggers a custom synth voice with pitch slide (`Hz/s`), exponential decay, stereo pan, and bell overtone mix.
    #[inline]
    pub fn play_voice(
        freq_hz: f32,
        slide_hz_per_sec: f32,
        amp: f32,
        decay: f32,
        pan: f32,
        bell_mix: f32,
    ) {
        crate::rt::with_app(|app| {
            app.synth
                .spawn_voice(freq_hz, slide_hz_per_sec, amp, decay, pan, bell_mix);
        });
    }

    #[inline]
    pub fn set_ambient_drone(enabled: bool, volume: f32) {
        crate::rt::with_app(|app| app.synth.set_ambient_drone(enabled, volume));
    }

    /// Sets the 3-note ambient drone chord frequencies in Hz.
    #[inline]
    pub fn set_drone_chord(freqs_hz: [f32; 3]) {
        crate::rt::with_app(|app| app.synth.set_drone_chord(freqs_hz));
    }

    #[inline]
    pub fn set_muted(muted: bool) {
        crate::rt::with_app(|app| app.synth.set_muted(muted));
    }

    #[inline]
    pub fn is_muted() -> bool {
        crate::rt::with_app(|app| app.synth.is_muted())
    }

    #[inline]
    pub fn set_volume(volume: f32) {
        crate::rt::with_app(|app| app.synth.set_master_volume(volume));
    }
}
