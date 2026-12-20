//! Plug-and-play background music streaming (`Music`) over SPU2 AutoDMA (`rps2-audio.irx`).
//!
//! Supports zero-CPU `.wav` (16-bit PCM) and Sony `.ads`/`.vag` (4-bit ADPCM) tracks from
//! `host:`, `cdrom0:`, `mass:`, `hdd0:` or embedded `&'static [u8]`, automatically pumped each
//! frame inside `next_frame()`.

use ps2_engine::adpcm_stream::{AdpcmError, AdpcmHeader, AdpcmStream};
use ps2_engine::audio_stream::{AudioStream, WavError, WavHeader};
use ps2_hal::critical::CriticalBorrowCell;
use ps2_io::audsrv::AudsrvError;
use ps2_io::fileio::{SeekFrom, SliceReader, VfsReadSeek};
use ps2_io::vfs::VfsError;

#[cfg(target_arch = "mips")]
use crate::fs::{FileHandle, Fs, OpenFlags};
use crate::sound::Sound;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicError {
    Io(VfsError),
    Wav(WavError),
    Adpcm(AdpcmError),
    Audio(AudsrvError),
    UnsupportedFormat,
}

impl From<VfsError> for MusicError {
    fn from(e: VfsError) -> Self {
        Self::Io(e)
    }
}

impl From<WavError> for MusicError {
    fn from(e: WavError) -> Self {
        Self::Wav(e)
    }
}

impl From<AdpcmError> for MusicError {
    fn from(e: AdpcmError) -> Self {
        Self::Adpcm(e)
    }
}

impl From<AudsrvError> for MusicError {
    fn from(e: AudsrvError) -> Self {
        Self::Audio(e)
    }
}

enum MusicSource {
    #[cfg(target_arch = "mips")]
    File(FileHandle),
    Bytes(SliceReader<'static>),
}

impl VfsReadSeek for MusicSource {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, VfsError> {
        match self {
            #[cfg(target_arch = "mips")]
            Self::File(f) => f.read(buf),
            Self::Bytes(r) => r.read(buf),
        }
    }

    fn seek(&mut self, pos: SeekFrom) -> Result<u64, VfsError> {
        match self {
            #[cfg(target_arch = "mips")]
            Self::File(f) => f.seek(pos),
            Self::Bytes(r) => r.seek(pos),
        }
    }
}

enum MusicCodec {
    Wav(AudioStream<8_192>),
    Adpcm(AdpcmStream<8_192>),
}

struct ActiveTrack {
    source: MusicSource,
    codec: MusicCodec,
}

struct MusicState {
    track: Option<ActiveTrack>,
    volume: f32,
}

impl MusicState {
    const fn new() -> Self {
        Self {
            track: None,
            volume: 1.0,
        }
    }
}

static MUSIC: CriticalBorrowCell<MusicState> = CriticalBorrowCell::new(MusicState::new());

#[inline]
fn vol_to_pct(v: f32) -> i32 {
    if v.is_finite() {
        (v.clamp(0.0, 1.0) * 100.0 + 0.5) as i32
    } else {
        0
    }
}

/// High-level streaming music controller (`Music::play`, `play_wav`, `play_adpcm`, `pause`, `stop`).
pub struct Music;

impl Music {
    /// Opens a `.wav` (PCM) or `.ads`/`.vag` (Sony ADPCM) file from any PS2 mount point
    /// (`host:`, `cdrom0:`, `mass:`, `hdd0:`) and starts streaming automatically every frame.
    pub fn play(path: &str, looping: bool) -> Result<(), MusicError> {
        #[cfg(target_arch = "mips")]
        {
            let mut src = MusicSource::File(Fs::open(path, OpenFlags::RDONLY)?);
            let mut probe = [0u8; 128];
            let n = src.read(&mut probe)?;
            src.seek(SeekFrom::Set(0))?;
            if n >= 12 && &probe[0..4] == b"RIFF" && &probe[8..12] == b"WAVE" {
                Self::start_wav_source(src, &probe[..n], looping)
            } else if n >= 40 && (&probe[0..4] == b"SShd" || &probe[0..4] == b"VAGp") {
                Self::start_adpcm_source(src, &probe[..n], looping)
            } else {
                Err(MusicError::UnsupportedFormat)
            }
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (path, looping);
            Err(MusicError::UnsupportedFormat)
        }
    }

    /// Streams a `.wav` (16-bit PCM) file from disk (`host:`, `cdrom0:`, `mass:`, `hdd0:`).
    pub fn play_wav(path: &str, looping: bool) -> Result<(), MusicError> {
        #[cfg(target_arch = "mips")]
        {
            let mut src = MusicSource::File(Fs::open(path, OpenFlags::RDONLY)?);
            let mut probe = [0u8; 128];
            let n = src.read(&mut probe)?;
            src.seek(SeekFrom::Set(0))?;
            Self::start_wav_source(src, &probe[..n], looping)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (path, looping);
            Err(MusicError::UnsupportedFormat)
        }
    }

    /// Streams an embedded `.wav` byte slice (`include_bytes!(...)`).
    pub fn play_wav_bytes(bytes: &'static [u8], looping: bool) -> Result<(), MusicError> {
        let probe_len = bytes.len().min(128);
        Self::start_wav_source(MusicSource::Bytes(SliceReader::new(bytes)), &bytes[..probe_len], looping)
    }

    /// Streams a Sony `.ads` (interleaved stereo ADPCM) or `.vag` (mono ADPCM) file from disk.
    pub fn play_adpcm(path: &str, looping: bool) -> Result<(), MusicError> {
        #[cfg(target_arch = "mips")]
        {
            let mut src = MusicSource::File(Fs::open(path, OpenFlags::RDONLY)?);
            let mut probe = [0u8; 64];
            let n = src.read(&mut probe)?;
            src.seek(SeekFrom::Set(0))?;
            Self::start_adpcm_source(src, &probe[..n], looping)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (path, looping);
            Err(MusicError::UnsupportedFormat)
        }
    }

    /// Streams an embedded `.ads` or `.vag` ADPCM byte slice (`include_bytes!(...)`).
    pub fn play_adpcm_bytes(bytes: &'static [u8], looping: bool) -> Result<(), MusicError> {
        let probe_len = bytes.len().min(64);
        Self::start_adpcm_source(
            MusicSource::Bytes(SliceReader::new(bytes)),
            &bytes[..probe_len],
            looping,
        )
    }

    fn start_wav_source(source: MusicSource, probe: &[u8], looping: bool) -> Result<(), MusicError> {
        let hdr = WavHeader::parse(probe)?;
        // Drop any previously open FileHandle before opening/starting the new stream
        MUSIC.with(|st| {
            st.track = None;
        });
        Sound::init()?;
        Sound::set_stream_format(hdr.to_audsrv_fmt())?;
        MUSIC.with(|st| {
            let mut stream = AudioStream::<8_192>::from_wav_header(hdr, looping);
            stream.set_volume(vol_to_pct(st.volume));
            stream.play();
            st.track = Some(ActiveTrack {
                source,
                codec: MusicCodec::Wav(stream),
            });
        });
        // Prime the SPU2 ring buffer immediately on PS2 hardware so playback begins glitch-free
        #[cfg(target_arch = "mips")]
        step_music();
        Ok(())
    }

    fn start_adpcm_source(source: MusicSource, probe: &[u8], looping: bool) -> Result<(), MusicError> {
        let hdr = AdpcmHeader::parse(probe)?;
        MUSIC.with(|st| {
            st.track = None;
        });
        Sound::init()?;
        Sound::set_stream_format(hdr.to_audsrv_fmt())?;
        MUSIC.with(|st| {
            let mut stream = AdpcmStream::<8_192>::from_header(hdr, looping);
            stream.set_volume(vol_to_pct(st.volume));
            stream.play();
            st.track = Some(ActiveTrack {
                source,
                codec: MusicCodec::Adpcm(stream),
            });
        });
        #[cfg(target_arch = "mips")]
        step_music();
        Ok(())
    }

    /// Pauses playback without losing the current position.
    pub fn pause() {
        MUSIC.with(|st| {
            if let Some(t) = st.track.as_mut() {
                match &mut t.codec {
                    MusicCodec::Wav(w) => w.pause(),
                    MusicCodec::Adpcm(a) => a.pause(),
                }
            }
        });
    }

    /// Resumes a paused music track.
    pub fn resume() {
        MUSIC.with(|st| {
            if let Some(t) = st.track.as_mut() {
                match &mut t.codec {
                    MusicCodec::Wav(w) => w.play(),
                    MusicCodec::Adpcm(a) => a.play(),
                }
            }
        });
    }

    /// Stops playback, releases the active file handle, and resumes the built-in `Synth` stream.
    pub fn stop() {
        let had_track = MUSIC.with(|st| st.track.take().is_some());
        if had_track {
            Sound::stop_stream();
        }
    }

    /// Returns `true` while a music track is actively playing.
    pub fn is_playing() -> bool {
        MUSIC.with(|st| {
            st.track.as_ref().is_some_and(|t| match &t.codec {
                MusicCodec::Wav(w) => w.is_playing(),
                MusicCodec::Adpcm(a) => a.is_playing(),
            })
        })
    }

    /// Sets normalized music volume (`0.0..=1.0`).
    pub fn set_volume(volume: f32) {
        let clamped = if volume.is_finite() { volume.clamp(0.0, 1.0) } else { 0.0 };
        let pct = vol_to_pct(clamped);
        MUSIC.with(|st| {
            st.volume = clamped;
            if let Some(t) = st.track.as_mut() {
                match &mut t.codec {
                    MusicCodec::Wav(w) => w.set_volume(pct),
                    MusicCodec::Adpcm(a) => a.set_volume(pct),
                }
            }
        });
    }

    #[inline]
    pub fn volume() -> f32 {
        MUSIC.with(|st| st.volume)
    }

    /// Current playback position in seconds (`0.0` if stopped).
    pub fn position_secs() -> f32 {
        MUSIC.with(|st| {
            st.track.as_ref().map_or(0.0, |t| match &t.codec {
                MusicCodec::Wav(w) => w.position_secs(),
                MusicCodec::Adpcm(a) => a.position_secs(),
            })
        })
    }

    /// Total duration of the active track in seconds (`0.0` if stopped).
    pub fn duration_secs() -> f32 {
        MUSIC.with(|st| {
            st.track.as_ref().map_or(0.0, |t| match &t.codec {
                MusicCodec::Wav(w) => w.duration_secs(),
                MusicCodec::Adpcm(a) => a.duration_secs(),
            })
        })
    }

    /// Seeks the active track to `secs` seconds.
    pub fn seek_secs(secs: f32) {
        MUSIC.with(|st| {
            if let Some(t) = st.track.as_mut() {
                match &mut t.codec {
                    MusicCodec::Wav(w) => w.seek_secs(secs),
                    MusicCodec::Adpcm(a) => a.seek_secs(secs),
                }
            }
        });
    }
}

/// Called automatically once per frame inside `next_frame()` (with interrupts ENABLED) to feed SPU2.
pub(crate) fn step_music() {
    // `CriticalBorrowCell` keeps interrupts ENABLED while borrowing in-place (zero stack copy!).
    let finished = MUSIC.with(|st| {
        let Some(track) = st.track.as_mut() else {
            return false;
        };

        #[cfg(target_arch = "mips")]
        let done = match &mut track.codec {
            MusicCodec::Wav(w) => {
                w.step_hardware(&mut track.source);
                !w.is_playing() && w.position_secs() >= w.duration_secs()
            }
            MusicCodec::Adpcm(a) => {
                a.step_hardware(&mut track.source);
                !a.is_playing() && a.position_secs() >= a.duration_secs()
            }
        };

        #[cfg(not(target_arch = "mips"))]
        let done = match &mut track.codec {
            MusicCodec::Wav(w) => {
                let _ = w.pull_next_chunk(&mut track.source, 1024);
                !w.is_playing()
            }
            MusicCodec::Adpcm(a) => {
                let _ = a.pull_next_pcm_chunk(&mut track.source, 1024);
                !a.is_playing()
            }
        };

        if done {
            st.track = None;
        }
        done
    });

    if finished {
        Sound::stop_stream();
    }
}
