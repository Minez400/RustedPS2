//! Embedded pure-Rust `rps2-audio.irx` SPU2 AutoDMA audio driver bridge for Cinema Video Player.

#[cfg(target_arch = "mips")]
const RPS2_AUDIO_IRX: Option<&'static [u8]> = ps2::embed_audio_irx!();

pub struct VideoAudioEngine {
    boot_attempted: bool,
    pub ready: bool,
    pub volume: i32,
    pub muted: bool,
    pub sample_rate: u16,
    pub channels: u16,
}

impl VideoAudioEngine {
    pub const fn new() -> Self {
        Self {
            boot_attempted: false,
            ready: false,
            volume: 85,
            muted: false,
            sample_rate: 24_000,
            channels: 1,
        }
    }

    /// Loads `rom0:LIBSD` + embedded `rps2-audio.irx` once and configures the SPU2 stream format.
    pub fn prepare(&mut self, sample_rate: u16, channels: u16) {
        if sample_rate == 0 || channels == 0 {
            return;
        }
        self.sample_rate = sample_rate;
        self.channels = channels;

        #[cfg(target_arch = "mips")]
        {
            use ps2::sound::{AudsrvFmt, Sound};
            if !self.boot_attempted {
                self.boot_attempted = true;
                let _ = ps2::system::System::load_irx("rom0:LIBSD", "");
                if let Some(irx) = RPS2_AUDIO_IRX {
                    if ps2::system::System::load_irx_buffer(irx, "").is_ok() && Sound::init().is_ok()
                    {
                        self.ready = true;
                    }
                }
            }
            if self.ready {
                let _ = Sound::set_stream_format(AudsrvFmt {
                    freq: i32::from(sample_rate),
                    bits: 16,
                    channels: i32::from(channels),
                });
                let eff_vol = if self.muted { 0 } else { self.volume };
                let _ = Sound::set_volume(eff_vol);
            }
        }
    }

    /// Feeds raw 16-bit LE PCM bytes into SPU2 AutoDMA ring buffer without blocking.
    pub fn feed_pcm(&self, pcm: &[u8]) {
        if !self.ready || pcm.is_empty() {
            return;
        }
        let _ = ps2::sound::Sound::feed_pcm(pcm);
    }

    pub fn adjust_volume(&mut self, delta: i32) {
        self.muted = false;
        self.volume = (self.volume + delta).clamp(0, 100);
        self.apply_volume();
    }

    pub fn set_paused(&mut self, paused: bool) {
        if !self.ready {
            return;
        }
        #[cfg(target_arch = "mips")]
        {
            if paused {
                let _ = ps2::sound::Sound::set_volume(0);
            } else {
                self.apply_volume();
            }
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = paused;
        }
    }

    pub fn stop(&mut self) {
        if !self.ready {
            return;
        }
        #[cfg(target_arch = "mips")]
        {
            ps2::sound::Sound::stop_stream();
        }
    }

    fn apply_volume(&self) {
        if !self.ready {
            return;
        }
        #[cfg(target_arch = "mips")]
        {
            let v = if self.muted { 0 } else { self.volume };
            let _ = ps2::sound::Sound::set_volume(v);
        }
    }
}
