//! Hardware-assisted MPEG1/2 video player driven by PS2 EE IPU (`0x1000_2000`) & DMAC Ch3/Ch4.

use ps2_formats::Qword;
use ps2_io::fileio::{SeekFrom, VfsReadSeek};
use ps2_io::ipu::{parse_mpeg_sequence_header, MpegSeqHeader};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoError {
    Io,
    MissingSequenceHeader,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoState {
    Stopped,
    Playing,
    Paused,
    Ended,
}

/// Zero-allocation streaming MPEG video controller over any [`VfsReadSeek`] bitstream source.
pub struct VideoPlayer<R: VfsReadSeek> {
    reader: R,
    header: MpegSeqHeader,
    state: VideoState,
    looping: bool,
    frame_index: u32,
    accum_secs: f32,
    feed_qwords: [Qword; 8],
    pending_off: usize,
    pending_qws: usize,
    carry: [u8; 16],
    carry_len: usize,
    read_buf: [u8; 2048],
    read_off: usize,
    read_len: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StreamStep {
    Fed,
    WaitFifo,
    Eof,
}

impl<R: VfsReadSeek> VideoPlayer<R> {
    pub fn new(mut reader: R) -> Result<Self, VideoError> {
        reader.seek(SeekFrom::Set(0)).map_err(|_| VideoError::Io)?;
        let mut probe = [0u8; 512];
        let n = reader.read(&mut probe).map_err(|_| VideoError::Io)?;
        let header =
            parse_mpeg_sequence_header(&probe[..n]).ok_or(VideoError::MissingSequenceHeader)?;
        reader.seek(SeekFrom::Set(0)).map_err(|_| VideoError::Io)?;

        Ok(Self {
            reader,
            header,
            state: VideoState::Stopped,
            looping: false,
            frame_index: 0,
            accum_secs: 0.0,
            feed_qwords: [Qword::ZERO; 8],
            pending_off: 0,
            pending_qws: 0,
            carry: [0; 16],
            carry_len: 0,
            read_buf: [0; 2048],
            read_off: 0,
            read_len: 0,
        })
    }

    #[inline]
    pub const fn dimensions(&self) -> (u16, u16) {
        (self.header.width, self.header.height)
    }

    #[inline]
    pub const fn fps(&self) -> f32 {
        self.header.fps_f32()
    }

    #[inline]
    pub const fn state(&self) -> VideoState {
        self.state
    }

    #[inline]
    pub const fn frame_index(&self) -> u32 {
        self.frame_index
    }

    #[inline]
    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    pub fn play(&mut self) {
        // Only reset IPU state when starting fresh (never wipe decoder state on resume from Paused).
        if matches!(self.state, VideoState::Stopped | VideoState::Ended) {
            self.carry_len = 0;
            self.pending_off = 0;
            self.pending_qws = 0;
            self.read_off = 0;
            self.read_len = 0;
            self.accum_secs = 0.0;
            if self.state == VideoState::Ended {
                self.frame_index = 0;
                let _ = self.reader.seek(SeekFrom::Set(0));
            }
            #[cfg(target_arch = "mips")]
            ps2_io::ipu::hw::ipu_reset(true);
        }
        self.state = VideoState::Playing;
    }

    pub fn pause(&mut self) {
        if self.state == VideoState::Playing {
            self.state = VideoState::Paused;
        }
    }

    pub fn stop(&mut self) {
        self.state = VideoState::Stopped;
        self.frame_index = 0;
        self.accum_secs = 0.0;
        self.carry_len = 0;
        self.pending_off = 0;
        self.pending_qws = 0;
        self.read_off = 0;
        self.read_len = 0;
        let _ = self.reader.seek(SeekFrom::Set(0));
    }

    /// Advances frame timing and feeds non-blocking chunks (`<= 8` QWs) into the IPU input FIFO.
    pub fn update(&mut self, dt: f32) {
        if self.state != VideoState::Playing || !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let frame_dt = 1.0 / self.header.fps_f32().max(1.0);
        self.accum_secs += dt;

        while self.accum_secs >= frame_dt {
            match self.stream_next_chunk() {
                StreamStep::Fed => {
                    self.accum_secs -= frame_dt;
                    self.frame_index += 1;
                }
                StreamStep::WaitFifo => {
                    // Preserve backlog without dropping bitstream QWs or advancing frame_index.
                    self.accum_secs = self.accum_secs.min(frame_dt);
                    break;
                }
                StreamStep::Eof => {
                    self.accum_secs = 0.0;
                    self.carry_len = 0;
                    self.pending_off = 0;
                    self.pending_qws = 0;
                    self.read_off = 0;
                    self.read_len = 0;
                    if self.looping {
                        let _ = self.reader.seek(SeekFrom::Set(0));
                        self.frame_index = 0;
                        #[cfg(target_arch = "mips")]
                        ps2_io::ipu::hw::ipu_reset(true);
                    } else {
                        self.state = VideoState::Ended;
                    }
                    break;
                }
            }
        }
    }

    fn drain_pending_fifo(&mut self) -> bool {
        if self.pending_off >= self.pending_qws {
            self.pending_off = 0;
            self.pending_qws = 0;
            return true;
        }
        #[cfg(target_arch = "mips")]
        {
            let sent = ps2_io::ipu::hw::ipu_try_feed_bitstream(
                &self.feed_qwords[self.pending_off..self.pending_qws],
            );
            self.pending_off += sent;
        }
        #[cfg(not(target_arch = "mips"))]
        {
            self.pending_off = self.pending_qws;
        }
        if self.pending_off >= self.pending_qws {
            self.pending_off = 0;
            self.pending_qws = 0;
            true
        } else {
            false
        }
    }

    fn read_buffered(&mut self, dst: &mut [u8]) -> Result<usize, ()> {
        if self.read_off >= self.read_len {
            let n = self.reader.read(&mut self.read_buf).map_err(|_| ())?;
            self.read_off = 0;
            self.read_len = n;
            if n == 0 {
                return Ok(0);
            }
        }
        let avail = self.read_len - self.read_off;
        let take = dst.len().min(avail);
        dst[..take].copy_from_slice(&self.read_buf[self.read_off..self.read_off + take]);
        self.read_off += take;
        Ok(take)
    }

    fn stream_next_chunk(&mut self) -> StreamStep {
        if self.pending_off < self.pending_qws {
            return if self.drain_pending_fifo() {
                StreamStep::Fed
            } else {
                StreamStep::WaitFifo
            };
        }

        // Cap chunk to 8 QWs (128 bytes = hardware `IPU_IN_FIFO` depth) while reading from the
        // underlying VFS in 2 KB blocks to slash SIFRPC / disc I/O overhead 16x.
        let mut raw = [0u8; 128];
        let mut full_qws = 0usize;
        for _ in 0..8 {
            if self.carry_len > 0 {
                raw[..self.carry_len].copy_from_slice(&self.carry[..self.carry_len]);
            }
            let Ok(n) = self.read_buffered(&mut raw[self.carry_len..]) else {
                return StreamStep::Eof;
            };
            let total = self.carry_len + n;
            if total == 0 {
                return StreamStep::Eof;
            }
            full_qws = if n == 0 {
                // Final EOF flush: zero-pad the last partial qword only at end of stream.
                raw[total..total.next_multiple_of(16).min(128)].fill(0);
                self.carry_len = 0;
                total.div_ceil(16).min(self.feed_qwords.len())
            } else {
                let aligned_bytes = total & !15;
                let rem = total - aligned_bytes;
                if rem > 0 {
                    self.carry[..rem].copy_from_slice(&raw[aligned_bytes..total]);
                }
                self.carry_len = rem;
                (aligned_bytes / 16).min(self.feed_qwords.len())
            };
            if full_qws > 0 {
                break;
            }
        }
        if full_qws == 0 {
            return StreamStep::WaitFifo;
        }
        for (q, dst_qw) in self.feed_qwords[..full_qws].iter_mut().enumerate() {
            let base = q * 16;
            let w0 = u32::from_le_bytes(raw[base..base + 4].try_into().unwrap());
            let w1 = u32::from_le_bytes(raw[base + 4..base + 8].try_into().unwrap());
            let w2 = u32::from_le_bytes(raw[base + 8..base + 12].try_into().unwrap());
            let w3 = u32::from_le_bytes(raw[base + 12..base + 16].try_into().unwrap());
            *dst_qw = Qword::from_u32_quad(w0, w1, w2, w3);
        }
        self.pending_off = 0;
        self.pending_qws = full_qws;
        if self.drain_pending_fifo() {
            StreamStep::Fed
        } else {
            StreamStep::WaitFifo
        }
    }
}
