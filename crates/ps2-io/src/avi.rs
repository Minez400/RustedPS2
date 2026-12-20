//! Zero-allocation `#![no_std]` RIFF `.AVI` demuxer (MJPEG / MPEG-2 video + PCM audio).
//!
//! Automatically flags heavy software-only codecs (H.264, XviD, DivX) so apps can guide users
//! to convert them via `rps2 cook-video` into hardware-friendly `.ps2vid` / MPEG-2 IPU streams.

use crate::audsrv::AudsrvFmt;
use crate::fileio::{SeekFrom, VfsReadSeek};
use crate::pss::MediaError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AviHeader {
    pub width: u32,
    pub height: u32,
    pub us_per_frame: u32,
    pub total_frames: u32,
    pub video_fourcc: [u8; 4],
    pub audio_sample_rate: u32,
    pub audio_channels: u16,
    pub audio_bits: u16,
    pub audio_format_tag: u16,
    pub movi_offset: u64,
    pub movi_size: u64,
}

impl AviHeader {
    #[inline]
    pub fn fps_f32(self) -> f32 {
        if self.us_per_frame == 0 {
            30.0
        } else {
            1_000_000.0 / self.us_per_frame as f32
        }
    }

    #[inline]
    pub fn is_mjpeg(self) -> bool {
        self.video_fourcc.eq_ignore_ascii_case(b"MJPG")
            || self.video_fourcc.eq_ignore_ascii_case(b"JPEG")
    }

    #[inline]
    pub fn is_mpeg2(self) -> bool {
        self.video_fourcc.eq_ignore_ascii_case(b"MPG2")
            || self.video_fourcc.eq_ignore_ascii_case(b"MPEG")
    }

    /// Returns `true` for codecs too heavy for the 294 MHz EE CPU (H.264, XviD, DivX, HEVC).
    #[inline]
    pub fn is_too_heavy_for_ps2(self) -> bool {
        !self.is_mjpeg() && !self.is_mpeg2()
    }

    #[inline]
    pub const fn to_audsrv_fmt(self) -> Option<AudsrvFmt> {
        if self.audio_format_tag == 1 && self.audio_sample_rate > 0 && self.audio_channels > 0 {
            Some(AudsrvFmt {
                freq: self.audio_sample_rate as i32,
                bits: self.audio_bits as i32,
                channels: self.audio_channels as i32,
            })
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AviChunkKind {
    Video,
    Audio,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AviChunk {
    pub kind: AviChunkKind,
    pub size: u32,
}

/// Zero-allocation streaming RIFF `.AVI` demuxer over any [`VfsReadSeek`].
pub struct AviDemuxer<R: VfsReadSeek> {
    reader: R,
    header: AviHeader,
    pos: u64,
    movi_end: u64,
}

impl<R: VfsReadSeek> AviDemuxer<R> {
    pub fn open(mut reader: R) -> Result<Self, MediaError> {
        reader.seek(SeekFrom::Set(0))?;
        let mut riff = [0u8; 12];
        read_exact(&mut reader, &mut riff)?;
        if &riff[0..4] != b"RIFF" || &riff[8..12] != b"AVI " {
            return Err(MediaError::InvalidHeader);
        }
        let riff_end = 8u64.saturating_add(u64::from(u32::from_le_bytes([
            riff[4], riff[5], riff[6], riff[7],
        ])));

        let mut hdr = AviHeader {
            width: 0,
            height: 0,
            us_per_frame: 33_333,
            total_frames: 0,
            video_fourcc: [0; 4],
            audio_sample_rate: 0,
            audio_channels: 0,
            audio_bits: 0,
            audio_format_tag: 0,
            movi_offset: 0,
            movi_size: 0,
        };

        let mut pos = 12u64;
        while pos + 8 <= riff_end {
            seek_u64(&mut reader, pos)?;
            let mut ch = [0u8; 8];
            if read_exact(&mut reader, &mut ch).is_err() {
                break;
            }
            let tag = [ch[0], ch[1], ch[2], ch[3]];
            let size = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]);
            let body_pos = pos + 8;
            let next_pos = body_pos + u64::from(size) + u64::from(size & 1);

            if &tag == b"LIST" && size >= 4 {
                let mut list_type = [0u8; 4];
                read_exact(&mut reader, &mut list_type)?;
                if &list_type == b"hdrl" {
                    parse_hdrl(&mut reader, body_pos + 4, body_pos + u64::from(size), &mut hdr)?;
                } else if &list_type == b"movi" {
                    hdr.movi_offset = body_pos + 4;
                    hdr.movi_size = u64::from(size - 4);
                    break;
                }
            }
            pos = next_pos;
        }

        if hdr.width == 0 || hdr.height == 0 || hdr.movi_offset == 0 {
            return Err(MediaError::InvalidHeader);
        }
        let movi_end = hdr.movi_offset + hdr.movi_size;
        seek_u64(&mut reader, hdr.movi_offset)?;
        Ok(Self {
            reader,
            header: hdr,
            pos: hdr.movi_offset,
            movi_end,
        })
    }

    #[inline]
    pub const fn header(&self) -> AviHeader {
        self.header
    }

    pub fn rewind(&mut self) -> Result<(), MediaError> {
        seek_u64(&mut self.reader, self.header.movi_offset)?;
        self.pos = self.header.movi_offset;
        Ok(())
    }

    /// Reads the next chunk header inside `LIST movi`, returning `Ok(None)` at the end of `movi`.
    pub fn next_chunk(&mut self) -> Result<Option<AviChunk>, MediaError> {
        while self.pos + 8 <= self.movi_end {
            let mut ch = [0u8; 8];
            if read_exact(&mut self.reader, &mut ch).is_err() {
                return Ok(None);
            }
            self.pos += 8;
            let tag = [ch[0], ch[1], ch[2], ch[3]];
            let size = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]);
            if &tag == b"LIST" && size >= 4 {
                // Unwrap `rec ` sub-lists seamlessly
                let mut sub = [0u8; 4];
                read_exact(&mut self.reader, &mut sub)?;
                self.pos += 4;
                continue;
            }
            let kind = match &tag[2..4] {
                b"dc" | b"db" => AviChunkKind::Video,
                b"wb" => AviChunkKind::Audio,
                _ => AviChunkKind::Other,
            };
            return Ok(Some(AviChunk { kind, size }));
        }
        Ok(None)
    }

    pub fn read_payload(&mut self, size: u32, dst: &mut [u8]) -> Result<usize, MediaError> {
        let sz = size as usize;
        let pad = u64::from(size & 1);
        if sz > dst.len() {
            self.skip_payload(size)?;
            return Ok(0);
        }
        read_exact(&mut self.reader, &mut dst[..sz])?;
        if pad > 0 {
            let mut dummy = [0u8; 1];
            let _ = self.reader.read(&mut dummy);
        }
        self.pos += u64::from(size) + pad;
        Ok(sz)
    }

    pub fn skip_payload(&mut self, size: u32) -> Result<(), MediaError> {
        let pad = u64::from(size & 1);
        self.pos += u64::from(size) + pad;
        seek_u64(&mut self.reader, self.pos)
    }
}

fn parse_hdrl<R: VfsReadSeek>(
    r: &mut R,
    start: u64,
    end: u64,
    hdr: &mut AviHeader,
) -> Result<(), MediaError> {
    let mut pos = start;
    let mut cur_stream_is_video = false;
    let mut cur_stream_is_audio = false;

    while pos + 8 <= end {
        seek_u64(r, pos)?;
        let mut ch = [0u8; 8];
        if read_exact(r, &mut ch).is_err() {
            break;
        }
        let tag = [ch[0], ch[1], ch[2], ch[3]];
        let size = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]);
        let body = pos + 8;
        let next = body + u64::from(size) + u64::from(size & 1);

        if &tag == b"avih" && size >= 40 {
            let mut b = [0u8; 40];
            read_exact(r, &mut b)?;
            hdr.us_per_frame = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            hdr.total_frames = u32::from_le_bytes([b[16], b[17], b[18], b[19]]);
            hdr.width = u32::from_le_bytes([b[32], b[33], b[34], b[35]]);
            hdr.height = u32::from_le_bytes([b[36], b[37], b[38], b[39]]);
        } else if &tag == b"LIST" && size >= 4 {
            let mut lt = [0u8; 4];
            read_exact(r, &mut lt)?;
            if &lt == b"strl" {
                parse_hdrl(r, body + 4, body + u64::from(size), hdr)?;
            }
        } else if &tag == b"strh" && size >= 8 {
            let mut b = [0u8; 8];
            read_exact(r, &mut b)?;
            cur_stream_is_video = &b[0..4] == b"vids";
            cur_stream_is_audio = &b[0..4] == b"auds";
            if cur_stream_is_video && hdr.video_fourcc == [0; 4] {
                hdr.video_fourcc = [b[4], b[5], b[6], b[7]];
            }
        } else if &tag == b"strf" {
            if cur_stream_is_video && size >= 20 {
                let mut b = [0u8; 20];
                read_exact(r, &mut b)?;
                let comp = [b[16], b[17], b[18], b[19]];
                if comp != [0; 4] {
                    hdr.video_fourcc = comp;
                }
            } else if cur_stream_is_audio && size >= 16 {
                let mut b = [0u8; 16];
                read_exact(r, &mut b)?;
                hdr.audio_format_tag = u16::from_le_bytes([b[0], b[1]]);
                hdr.audio_channels = u16::from_le_bytes([b[2], b[3]]);
                hdr.audio_sample_rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
                hdr.audio_bits = u16::from_le_bytes([b[14], b[15]]);
            }
        }
        pos = next;
    }
    Ok(())
}

fn seek_u64<R: VfsReadSeek>(r: &mut R, pos: u64) -> Result<(), MediaError> {
    let off = i32::try_from(pos).map_err(|_| MediaError::UnexpectedEof)?;
    r.seek(SeekFrom::Set(off))?;
    Ok(())
}

fn read_exact<R: VfsReadSeek>(r: &mut R, dst: &mut [u8]) -> Result<(), MediaError> {
    let mut got = 0usize;
    while got < dst.len() {
        let n = r.read(&mut dst[got..])?;
        if n == 0 {
            return Err(MediaError::UnexpectedEof);
        }
        got += n;
    }
    Ok(())
}
