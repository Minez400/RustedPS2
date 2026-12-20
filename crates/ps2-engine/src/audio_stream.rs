//! Streaming WAV PCM audio decoder and ring-chunk feeder (`#![no_std]`, zero heap).

use ps2_io::audsrv::AudsrvFmt;
use ps2_io::fileio::{SeekFrom, VfsReadSeek};
use ps2_io::vfs::VfsError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WavError {
    InvalidHeader,
    UnsupportedEncoding,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WavHeader {
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    pub channels: u16,
    pub data_offset: usize,
    pub data_size: usize,
}

impl WavHeader {
    pub fn parse(bytes: &[u8]) -> Result<Self, WavError> {
        if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err(WavError::InvalidHeader);
        }
        let mut cursor = 12usize;
        let mut fmt_found = None;
        let mut data_span = None;

        while bytes.len().saturating_sub(cursor) >= 8 {
            let tag = &bytes[cursor..cursor + 4];
            let chunk_size = u32::from_le_bytes([
                bytes[cursor + 4],
                bytes[cursor + 5],
                bytes[cursor + 6],
                bytes[cursor + 7],
            ]) as usize;
            let body_start = cursor + 8;
            if tag == b"fmt " && bytes.len().saturating_sub(body_start) >= 16 {
                let audio_fmt = u16::from_le_bytes([bytes[body_start], bytes[body_start + 1]]);
                let is_pcm = if audio_fmt == 1 {
                    true
                } else if audio_fmt == 0xFFFE && chunk_size >= 40 && bytes.len().saturating_sub(body_start) >= 40 {
                    // WAVE_FORMAT_EXTENSIBLE: SubFormat GUID starts at offset 24; PCM = 0x0001.
                    u16::from_le_bytes([bytes[body_start + 24], bytes[body_start + 25]]) == 1
                } else {
                    false
                };
                if !is_pcm {
                    return Err(WavError::UnsupportedEncoding);
                }
                let channels = u16::from_le_bytes([bytes[body_start + 2], bytes[body_start + 3]]);
                let sample_rate = u32::from_le_bytes([
                    bytes[body_start + 4],
                    bytes[body_start + 5],
                    bytes[body_start + 6],
                    bytes[body_start + 7],
                ]);
                let bits = u16::from_le_bytes([bytes[body_start + 14], bytes[body_start + 15]]);
                if sample_rate == 0 || !matches!(channels, 1 | 2) || !matches!(bits, 8 | 16) {
                    return Err(WavError::UnsupportedEncoding);
                }
                fmt_found = Some((sample_rate, bits, channels));
            } else if tag == b"data" {
                data_span = Some((body_start, chunk_size));
            }
            if fmt_found.is_some() && data_span.is_some() {
                break;
            }
            let Some(padded) = chunk_size.checked_add(chunk_size & 1) else {
                break;
            };
            let Some(next) = body_start.checked_add(padded) else {
                break;
            };
            cursor = next;
        }

        let (sample_rate, bits_per_sample, channels) = fmt_found.ok_or(WavError::InvalidHeader)?;
        let (data_offset, data_size) = data_span.ok_or(WavError::InvalidHeader)?;
        Ok(Self {
            sample_rate,
            bits_per_sample,
            channels,
            data_offset,
            data_size,
        })
    }

    #[inline]
    pub const fn to_audsrv_fmt(self) -> AudsrvFmt {
        AudsrvFmt {
            freq: self.sample_rate as i32,
            bits: self.bits_per_sample as i32,
            channels: self.channels as i32,
        }
    }
}

/// Chunked PCM audio stream state machine supporting pause/resume, volume, and seamless looping.
pub struct AudioStream<const CHUNK_BUF: usize> {
    header: WavHeader,
    looping: bool,
    playing: bool,
    cursor_in_data: usize,
    reader_pos: Option<usize>,
    volume: i32,
    volume_dirty: bool,
    buf: [u8; CHUNK_BUF],
}

impl<const CHUNK_BUF: usize> AudioStream<CHUNK_BUF> {
    pub const fn from_wav_header(header: WavHeader, looping: bool) -> Self {
        Self {
            header,
            looping,
            playing: false,
            cursor_in_data: 0,
            reader_pos: None,
            volume: 100,
            volume_dirty: true,
            buf: [0; CHUNK_BUF],
        }
    }

    #[inline]
    pub const fn header(&self) -> WavHeader {
        self.header
    }

    #[inline]
    pub const fn is_playing(&self) -> bool {
        self.playing
    }

    #[inline]
    pub fn play(&mut self) {
        self.playing = true;
    }

    #[inline]
    pub fn pause(&mut self) {
        self.playing = false;
    }

    #[inline]
    pub fn stop(&mut self) {
        self.playing = false;
        self.cursor_in_data = 0;
        self.reader_pos = None;
    }

    #[inline]
    pub fn set_volume(&mut self, vol_0_to_100: i32) {
        let clamped = vol_0_to_100.clamp(0, 100);
        if clamped != self.volume {
            self.volume = clamped;
            self.volume_dirty = true;
        }
    }

    #[inline]
    pub const fn volume(&self) -> i32 {
        self.volume
    }

    /// Total duration of the PCM stream in seconds (`f32`).
    pub fn duration_secs(&self) -> f32 {
        let bps = self.bytes_per_sec();
        if bps == 0 {
            0.0
        } else {
            self.header.data_size as f32 / bps as f32
        }
    }

    /// Current playback position in seconds (`f32`).
    pub fn position_secs(&self) -> f32 {
        let bps = self.bytes_per_sec();
        if bps == 0 {
            0.0
        } else {
            self.cursor_in_data as f32 / bps as f32
        }
    }

    /// Seeks to `secs` seconds (frame-aligned, clamped to stream duration).
    pub fn seek_secs(&mut self, secs: f32) {
        let frame_bytes =
            (usize::from(self.header.channels) * usize::from(self.header.bits_per_sample / 8)).max(1);
        let bps = self.bytes_per_sec();
        if bps == 0 {
            return;
        }
        let raw = (secs.max(0.0) * bps as f32) as usize;
        let max_aligned = self.header.data_size - (self.header.data_size % frame_bytes);
        self.cursor_in_data = (raw - (raw % frame_bytes)).min(max_aligned);
        self.reader_pos = None;
    }

    #[inline]
    fn bytes_per_sec(&self) -> usize {
        self.header.sample_rate as usize
            * usize::from(self.header.channels)
            * usize::from(self.header.bits_per_sample / 8)
    }

    /// Reads the next PCM slice (`<= CHUNK_BUF` and `<= max_bytes`) from `reader`, advancing
    /// cursor and wrapping to start if `looping` reaches end-of-data.
    pub fn pull_next_chunk<R: VfsReadSeek>(
        &mut self,
        reader: &mut R,
        max_bytes: usize,
    ) -> Result<&[u8], VfsError> {
        if !self.playing || CHUNK_BUF == 0 || max_bytes == 0 || self.header.data_size == 0 {
            return Ok(&[]);
        }
        if self.cursor_in_data >= self.header.data_size {
            if self.looping {
                self.cursor_in_data = 0;
            } else {
                self.playing = false;
                return Ok(&[]);
            }
        }
        let remaining = self.header.data_size - self.cursor_in_data;
        let frame_bytes =
            (usize::from(self.header.channels) * usize::from(self.header.bits_per_sample / 8)).max(1);
        let remaining_aligned = remaining - (remaining % frame_bytes);
        if remaining_aligned == 0 {
            if self.looping && self.cursor_in_data > 0 {
                self.cursor_in_data = 0;
            } else {
                self.playing = false;
            }
            return Ok(&[]);
        }
        let max_aligned = {
            let cap = CHUNK_BUF.min(max_bytes);
            cap - (cap % frame_bytes)
        };
        if max_aligned == 0 {
            return Ok(&[]);
        }
        let want = remaining_aligned.min(max_aligned);
        let abs_offset = self
            .header
            .data_offset
            .checked_add(self.cursor_in_data)
            .ok_or(VfsError::CorruptOffsets)?;
        if self.reader_pos != Some(abs_offset) {
            let seek_i32 = i32::try_from(abs_offset).map_err(|_| VfsError::CorruptOffsets)?;
            reader.seek(SeekFrom::Set(seek_i32))?;
            self.reader_pos = Some(abs_offset);
        }
        let n = match reader.read(&mut self.buf[..want]) {
            Ok(n) => n,
            Err(e) => {
                self.reader_pos = None;
                return Err(e);
            }
        };
        self.reader_pos = Some(abs_offset + n);
        let aligned_n = n - (n % frame_bytes);
        if aligned_n == 0 {
            if self.looping && self.cursor_in_data > 0 {
                self.cursor_in_data = 0;
            } else {
                self.playing = false;
            }
            return Ok(&[]);
        }
        self.cursor_in_data += aligned_n;
        if self.cursor_in_data + frame_bytes > self.header.data_size {
            if self.looping {
                self.cursor_in_data = 0;
            } else {
                self.playing = false;
            }
        }
        Ok(&self.buf[..aligned_n])
    }

    /// Pumps `AUDSRV` IOP ring buffer cleanly using a high-water mark so SIF/FILEIO RPCs run
    /// in large bursts (~16 KB every few frames) instead of every frame, preventing IOP/padman stalls.
    #[cfg(target_arch = "mips")]
    pub fn step_hardware<R: VfsReadSeek>(&mut self, reader: &mut R) {
        if !self.playing {
            return;
        }
        if self.volume_dirty {
            let _ = ps2_io::audsrv::hw::audsrv_set_volume(self.volume);
            self.volume_dirty = false;
        }
        let queued = ps2_io::audsrv::hw::audsrv_queued().unwrap_or(0);
        // Keep ~24 KB queued (~125 ms at 48 kHz stereo); skip FILEIO/PlayAudio RPC when healthy.
        if queued >= 24_576 {
            return;
        }
        let avail = 65_532usize.saturating_sub(queued);
        if avail < 2048 {
            return;
        }
        let want = avail.min(CHUNK_BUF).min(8_192);
        if let Ok(chunk) = self.pull_next_chunk(reader, want) {
            if !chunk.is_empty() {
                let _ = ps2_io::audsrv::hw::audsrv_play_audio(chunk);
            }
        }
    }
}
