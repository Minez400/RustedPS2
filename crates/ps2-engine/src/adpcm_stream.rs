//! Zero-allocation Sony PS2 ADPCM (`.ads` stereo interleaved & `.vag` mono) streaming decoder (`#![no_std]`).
//!
//! Uses exact SPU2 4-bit ADPCM predictor math (`[(0,0), (60,0), (115,-52), (98,-55), (122,-60)] / 64`)
//! so compressed 3.5:1 tracks stream cleanly from `host:`, `cdrom0:`, `mass:`, or `hdd0:` into `rps2-audio.irx`.

use ps2_formats::{MAGIC_VAGP, VAG_BLOCK_BYTES, VAG_HEADER_SIZE, VAG_SAMPLES_PER_BLOCK};
use ps2_io::audsrv::AudsrvFmt;
use ps2_io::fileio::{SeekFrom, VfsReadSeek};
use ps2_io::vfs::VfsError;

/// Sony PS2 `.ads` interleaved ADPCM header magic (`SShd` + `SSbd`).
pub const MAGIC_SSHD: [u8; 4] = *b"SShd";
pub const MAGIC_SSBD: [u8; 4] = *b"SSbd";
pub const ADS_HEADER_SIZE: usize = 40;

const SPU_FILTERS: [(i32, i32); 5] = [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdpcmError {
    InvalidHeader,
    UnsupportedFormat,
}

/// Parsed metadata for a Sony PS2 `.ads` (interleaved stereo/mono) or `.vag` (mono) ADPCM stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdpcmHeader {
    pub sample_rate: u32,
    pub channels: u16,
    /// Interleave block size per channel in bytes (for stereo `.ads`, must be a multiple of 16).
    pub interleave: usize,
    pub data_offset: usize,
    pub data_size: usize,
}

impl AdpcmHeader {
    /// Parses either a Sony `.ads` (`SShd` + `SSbd`, 40 bytes) or `.vag` (`VAGp`, 48 bytes) header.
    pub fn parse(bytes: &[u8]) -> Result<Self, AdpcmError> {
        if bytes.len() >= ADS_HEADER_SIZE && bytes[0..4] == MAGIC_SSHD {
            return Self::parse_ads(bytes);
        }
        if bytes.len() >= VAG_HEADER_SIZE && bytes[0..4] == MAGIC_VAGP {
            return Self::parse_vag(bytes);
        }
        Err(AdpcmError::InvalidHeader)
    }

    fn parse_ads(bytes: &[u8]) -> Result<Self, AdpcmError> {
        let hdr_size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        if hdr_size < 24 || bytes.len() < 8 + hdr_size + 8 {
            return Err(AdpcmError::InvalidHeader);
        }
        let codec = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        // Codec 0x10 = PS2 4-bit ADPCM
        if codec != 0x10 {
            return Err(AdpcmError::UnsupportedFormat);
        }
        let sample_rate = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
        let channels = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]) as u16;
        let interleave = u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]) as usize;
        if sample_rate == 0 || !matches!(channels, 1 | 2) {
            return Err(AdpcmError::UnsupportedFormat);
        }
        if channels == 2 && (interleave == 0 || !interleave.is_multiple_of(VAG_BLOCK_BYTES)) {
            return Err(AdpcmError::UnsupportedFormat);
        }
        let bd_off = 8 + hdr_size;
        if bytes[bd_off..bd_off + 4] != MAGIC_SSBD {
            return Err(AdpcmError::InvalidHeader);
        }
        let data_size = u32::from_le_bytes([
            bytes[bd_off + 4],
            bytes[bd_off + 5],
            bytes[bd_off + 6],
            bytes[bd_off + 7],
        ]) as usize;
        Ok(Self {
            sample_rate,
            channels,
            interleave: if channels == 1 { VAG_BLOCK_BYTES } else { interleave },
            data_offset: bd_off + 8,
            data_size,
        })
    }

    fn parse_vag(bytes: &[u8]) -> Result<Self, AdpcmError> {
        let data_size = u32::from_be_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
        let sample_rate = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        if sample_rate == 0 {
            return Err(AdpcmError::UnsupportedFormat);
        }
        Ok(Self {
            sample_rate,
            channels: 1,
            interleave: VAG_BLOCK_BYTES,
            data_offset: VAG_HEADER_SIZE,
            data_size,
        })
    }

    #[inline]
    pub const fn to_audsrv_fmt(self) -> AudsrvFmt {
        AudsrvFmt {
            freq: self.sample_rate as i32,
            bits: 16,
            channels: self.channels as i32,
        }
    }

    /// Total duration in seconds (`f32`).
    pub fn duration_secs(self) -> f32 {
        if self.sample_rate == 0 || self.channels == 0 {
            return 0.0;
        }
        let blocks_per_ch = self.data_size / (VAG_BLOCK_BYTES * usize::from(self.channels));
        let total_samples = blocks_per_ch * VAG_SAMPLES_PER_BLOCK;
        total_samples as f32 / self.sample_rate as f32
    }
}

/// Stateful single-channel Sony SPU2 4-bit ADPCM decoder (`16` bytes -> `28` `i16` samples).
#[derive(Clone, Copy, Debug, Default)]
pub struct AdpcmChannelState {
    old: i32,
    older: i32,
}

impl AdpcmChannelState {
    #[inline]
    pub fn reset(&mut self) {
        self.old = 0;
        self.older = 0;
    }

    /// Decodes one 16-byte SPU2 ADPCM block into 28 signed 16-bit PCM samples.
    /// Returns `true` if the block carries the SPU2 end-of-stream flag (`flags & 1 != 0`).
    pub fn decode_block(&mut self, block: &[u8; VAG_BLOCK_BYTES], out: &mut [i16; VAG_SAMPLES_PER_BLOCK]) -> bool {
        let shift = (block[0] & 0x0F).min(12) as i32;
        let filter_idx = usize::from(block[0] >> 4).min(SPU_FILTERS.len() - 1);
        let flags = block[1];
        let (f0, f1) = SPU_FILTERS[filter_idx];

        if flags == 0x07 {
            *out = [0; VAG_SAMPLES_PER_BLOCK];
            return true;
        }

        let mut old = self.old;
        let mut older = self.older;
        for pair in 0..14 {
            let byte = block[2 + pair];
            let lo = ((i32::from(byte & 0x0F)) << 28) >> 28;
            let hi = ((i32::from(byte >> 4)) << 28) >> 28;

            let s0 = (((lo << 12) >> shift) + ((old * f0 + older * f1 + 32) >> 6)).clamp(-32768, 32767);
            older = old;
            old = s0;
            out[pair * 2] = s0 as i16;

            let s1 = (((hi << 12) >> shift) + ((old * f0 + older * f1 + 32) >> 6)).clamp(-32768, 32767);
            older = old;
            old = s1;
            out[pair * 2 + 1] = s1 as i16;
        }
        self.old = old;
        self.older = older;
        (flags & 0x01) != 0
    }
}

/// Chunked `.ads` / `.vag` ADPCM stream that decodes into 16-bit PCM chunks for `rps2-audio.irx`.
pub struct AdpcmStream<const OUT_BUF: usize> {
    header: AdpcmHeader,
    looping: bool,
    playing: bool,
    cursor_in_data: usize,
    /// Offset within the current stereo interleave stride (`0..interleave`).
    interleave_pos: usize,
    reader_pos: Option<usize>,
    volume: i32,
    volume_dirty: bool,
    ch_state: [AdpcmChannelState; 2],
    out_buf: [u8; OUT_BUF],
}

impl<const OUT_BUF: usize> AdpcmStream<OUT_BUF> {
    pub const fn from_header(header: AdpcmHeader, looping: bool) -> Self {
        Self {
            header,
            looping,
            playing: false,
            cursor_in_data: 0,
            interleave_pos: 0,
            reader_pos: None,
            volume: 100,
            volume_dirty: true,
            ch_state: [AdpcmChannelState { old: 0, older: 0 }; 2],
            out_buf: [0; OUT_BUF],
        }
    }

    #[inline]
    pub const fn header(&self) -> AdpcmHeader {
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

    pub fn stop(&mut self) {
        self.playing = false;
        self.reset_cursor();
    }

    fn reset_cursor(&mut self) {
        self.cursor_in_data = 0;
        self.interleave_pos = 0;
        self.reader_pos = None;
        self.ch_state[0].reset();
        self.ch_state[1].reset();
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

    #[inline]
    pub fn duration_secs(&self) -> f32 {
        self.header.duration_secs()
    }

    pub fn position_secs(&self) -> f32 {
        if self.header.sample_rate == 0 || self.header.channels == 0 {
            return 0.0;
        }
        let blocks_done = if self.header.channels == 1 {
            self.cursor_in_data / VAG_BLOCK_BYTES
        } else {
            let stride = self.header.interleave * 2;
            let full_strides = self.cursor_in_data / stride;
            let blocks_in_stride = self.header.interleave / VAG_BLOCK_BYTES;
            full_strides * blocks_in_stride + (self.interleave_pos / VAG_BLOCK_BYTES)
        };
        (blocks_done * VAG_SAMPLES_PER_BLOCK) as f32 / self.header.sample_rate as f32
    }

    pub fn seek_secs(&mut self, secs: f32) {
        if self.header.sample_rate == 0 || self.header.channels == 0 {
            return;
        }
        let clamped = secs.max(0.0);
        let target_samples = (clamped * self.header.sample_rate as f32) as usize;
        let target_blocks = target_samples / VAG_SAMPLES_PER_BLOCK;
        self.ch_state[0].reset();
        self.ch_state[1].reset();
        self.reader_pos = None;

        if self.header.channels == 1 {
            let max_blocks = self.header.data_size / VAG_BLOCK_BYTES;
            self.cursor_in_data = target_blocks.min(max_blocks) * VAG_BLOCK_BYTES;
            self.interleave_pos = 0;
        } else {
            let blocks_per_stride = (self.header.interleave / VAG_BLOCK_BYTES).max(1);
            let stride = self.header.interleave * 2;
            let max_strides = self.header.data_size / stride;
            let stride_idx = (target_blocks / blocks_per_stride).min(max_strides);
            let rem_blocks = if stride_idx < max_strides {
                target_blocks % blocks_per_stride
            } else {
                0
            };
            self.cursor_in_data = stride_idx * stride;
            self.interleave_pos = rem_blocks * VAG_BLOCK_BYTES;
        }
    }

    fn read_exact_at<R: VfsReadSeek>(&mut self, reader: &mut R, abs_off: usize, dst: &mut [u8]) -> Result<bool, VfsError> {
        if self.reader_pos != Some(abs_off) {
            let seek_i32 = i32::try_from(abs_off).map_err(|_| VfsError::CorruptOffsets)?;
            reader.seek(SeekFrom::Set(seek_i32))?;
            self.reader_pos = Some(abs_off);
        }
        let mut got = 0usize;
        while got < dst.len() {
            let n = match reader.read(&mut dst[got..]) {
                Ok(n) => n,
                Err(e) => {
                    self.reader_pos = None;
                    return Err(e);
                }
            };
            if n == 0 {
                self.reader_pos = Some(abs_off + got);
                return Ok(false);
            }
            got += n;
        }
        self.reader_pos = Some(abs_off + got);
        Ok(true)
    }

    /// Decodes the next PCM16 little-endian slice (`<= OUT_BUF` and `<= max_bytes`) from `reader`.
    pub fn pull_next_pcm_chunk<R: VfsReadSeek>(
        &mut self,
        reader: &mut R,
        max_bytes: usize,
    ) -> Result<&[u8], VfsError> {
        if !self.playing || self.header.data_size == 0 {
            return Ok(&[]);
        }
        let ch = usize::from(self.header.channels);
        let bytes_per_decoded_block = VAG_SAMPLES_PER_BLOCK * 2 * ch;
        let cap = OUT_BUF.min(max_bytes);
        if cap < bytes_per_decoded_block {
            return Ok(&[]);
        }

        let mut written = 0usize;
        while written + bytes_per_decoded_block <= cap {
            if ch == 1 {
                if self.cursor_in_data + VAG_BLOCK_BYTES > self.header.data_size {
                    if self.looping {
                        self.reset_cursor();
                    } else {
                        self.playing = false;
                        break;
                    }
                }
                let abs = self.header.data_offset + self.cursor_in_data;
                let mut blk = [0u8; VAG_BLOCK_BYTES];
                if !self.read_exact_at(reader, abs, &mut blk)? {
                    self.playing = false;
                    break;
                }
                self.cursor_in_data += VAG_BLOCK_BYTES;
                let mut pcm = [0i16; VAG_SAMPLES_PER_BLOCK];
                let ended = self.ch_state[0].decode_block(&blk, &mut pcm);
                for &s in &pcm {
                    let le = s.to_le_bytes();
                    self.out_buf[written] = le[0];
                    self.out_buf[written + 1] = le[1];
                    written += 2;
                }
                if ended {
                    if self.looping {
                        self.reset_cursor();
                    } else {
                        self.playing = false;
                        break;
                    }
                }
            } else {
                let stride = self.header.interleave * 2;
                if self.cursor_in_data + stride > self.header.data_size {
                    if self.looping {
                        self.reset_cursor();
                    } else {
                        self.playing = false;
                        break;
                    }
                }
                let left_off = self.header.data_offset + self.cursor_in_data + self.interleave_pos;
                let right_off = left_off + self.header.interleave;
                let mut blk_l = [0u8; VAG_BLOCK_BYTES];
                let mut blk_r = [0u8; VAG_BLOCK_BYTES];
                if !self.read_exact_at(reader, left_off, &mut blk_l)?
                    || !self.read_exact_at(reader, right_off, &mut blk_r)?
                {
                    self.playing = false;
                    break;
                }
                self.interleave_pos += VAG_BLOCK_BYTES;
                if self.interleave_pos >= self.header.interleave {
                    self.interleave_pos = 0;
                    self.cursor_in_data += stride;
                }
                let mut pcm_l = [0i16; VAG_SAMPLES_PER_BLOCK];
                let mut pcm_r = [0i16; VAG_SAMPLES_PER_BLOCK];
                let end_l = self.ch_state[0].decode_block(&blk_l, &mut pcm_l);
                let end_r = self.ch_state[1].decode_block(&blk_r, &mut pcm_r);
                for i in 0..VAG_SAMPLES_PER_BLOCK {
                    let l = pcm_l[i].to_le_bytes();
                    let r = pcm_r[i].to_le_bytes();
                    self.out_buf[written] = l[0];
                    self.out_buf[written + 1] = l[1];
                    self.out_buf[written + 2] = r[0];
                    self.out_buf[written + 3] = r[1];
                    written += 4;
                }
                if end_l || end_r {
                    if self.looping {
                        self.reset_cursor();
                    } else {
                        self.playing = false;
                        break;
                    }
                }
            }
        }
        Ok(&self.out_buf[..written])
    }

    /// Pumps `AUDSRV` IOP ring buffer cleanly using a high-water mark to avoid per-frame SIF congestion.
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
        if queued >= 24_576 {
            return;
        }
        let avail = 65_532usize.saturating_sub(queued);
        if avail < 2048 {
            return;
        }
        let want = avail.min(OUT_BUF).min(8_192);
        if let Ok(chunk) = self.pull_next_pcm_chunk(reader, want) {
            if !chunk.is_empty() {
                let _ = ps2_io::audsrv::hw::audsrv_play_audio(chunk);
            }
        }
    }
}
