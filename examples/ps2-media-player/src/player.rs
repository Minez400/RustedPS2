//! Media scanner (`host:`), 32 KB buffered reader, and RGB5551 MJPEG + synced PCM playback runtime.

use core::fmt::Write;

use ps2::fs::{fio_dclose, fio_dopen, fio_dread, FileHandle, Fs, IoDirent, OpenFlags, SeekFrom, VfsReadSeek};
use ps2::prelude::*;
use ps2::raw::engine::image_decode::decode_image_auto;
use ps2::raw::io::vfs::VfsError;
use ps2::sound::Sound;
use ps2::video::{AviChunkKind, AviDemuxer, Ps2VidChunkKind, Ps2VidCodec, Ps2VidDemuxer};

pub const MAX_ENTRIES: usize = 32;
pub const MAX_VID_W: usize = 320;
pub const MAX_VID_H: usize = 240;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Wav,
    Adpcm,
    Ps2Vid,
    Avi,
}

impl MediaKind {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Wav => "WAV",
            Self::Adpcm => "ADS",
            Self::Ps2Vid => "VID",
            Self::Avi => "AVI",
        }
    }

    pub const fn is_audio(self) -> bool {
        matches!(self, Self::Wav | Self::Adpcm)
    }
}

#[derive(Clone, Copy)]
pub struct MediaEntry {
    pub name: StackStr<48>,
    pub path: StackStr<64>,
    pub kind: MediaKind,
}

impl MediaEntry {
    pub const EMPTY: Self = Self {
        name: StackStr::new(),
        path: StackStr::new(),
        kind: MediaKind::Wav,
    };
}

fn classify_ext(name: &str) -> Option<MediaKind> {
    let (_, ext) = name.rsplit_once('.')?;
    if ext.eq_ignore_ascii_case("wav") {
        Some(MediaKind::Wav)
    } else if ext.eq_ignore_ascii_case("ads") || ext.eq_ignore_ascii_case("vag") {
        Some(MediaKind::Adpcm)
    } else if ext.eq_ignore_ascii_case("ps2vid") {
        Some(MediaKind::Ps2Vid)
    } else if ext.eq_ignore_ascii_case("avi") {
        Some(MediaKind::Avi)
    } else {
        None
    }
}

pub fn scan_host_media(out: &mut [MediaEntry; MAX_ENTRIES]) -> usize {
    let Ok(fd) = fio_dopen("host:.") else {
        return 0;
    };
    let mut count = 0usize;
    let mut dirent = IoDirent::zeroed();
    while count < MAX_ENTRIES {
        match fio_dread(fd, &mut dirent) {
            Ok(true) => {
                let name = dirent.name_str();
                if let Some(kind) = classify_ext(name) {
                    let mut entry = MediaEntry::EMPTY;
                    entry.kind = kind;
                    let _ = entry.name.write_str(name);
                    let _ = entry.path.write_str("host:");
                    let _ = entry.path.write_str(name);
                    out[count] = entry;
                    count += 1;
                }
            }
            _ => break,
        }
    }
    let _ = fio_dclose(fd);
    count
}

/// 32 KB buffered reader around `FileHandle` to eliminate small 8/12-byte SIFRPC `fio_read` calls.
pub struct BufFileReader {
    file: FileHandle,
    buf: [u8; 32_768],
    pos: usize,
    len: usize,
    file_pos: u64,
}

impl BufFileReader {
    pub fn new(file: FileHandle) -> Self {
        Self {
            file,
            buf: [0; 32_768],
            pos: 0,
            len: 0,
            file_pos: 0,
        }
    }
}

impl VfsReadSeek for BufFileReader {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, VfsError> {
        let mut total = 0usize;
        while total < out.len() {
            if self.pos < self.len {
                let avail = self.len - self.pos;
                let take = avail.min(out.len() - total);
                out[total..total + take].copy_from_slice(&self.buf[self.pos..self.pos + take]);
                self.pos += take;
                self.file_pos += take as u64;
                total += take;
            } else {
                self.pos = 0;
                self.len = self.file.read(&mut self.buf)?;
                if self.len == 0 {
                    break;
                }
            }
        }
        Ok(total)
    }

    fn seek(&mut self, pos: SeekFrom) -> Result<u64, VfsError> {
        let new_pos = self.file.seek(pos)?;
        self.pos = 0;
        self.len = 0;
        self.file_pos = new_pos;
        Ok(new_pos)
    }
}

enum VideoBackend {
    Ps2Vid(Ps2VidDemuxer<BufFileReader>),
    Avi(AviDemuxer<BufFileReader>),
}

/// Static scratch buffers (kept out of EE stack — 64 KB compressed chunk + RGBA + RGB5551).
pub struct VideoScratch {
    pub chunk: [u8; 64 * 1024],
    pub rgba: [u8; MAX_VID_W * MAX_VID_H * 4],
    pub rgb5551: [u8; MAX_VID_W * MAX_VID_H * 2],
}

impl VideoScratch {
    pub const fn new() -> Self {
        Self {
            chunk: [0; 64 * 1024],
            rgba: [0; MAX_VID_W * MAX_VID_H * 4],
            rgb5551: [0; MAX_VID_W * MAX_VID_H * 2],
        }
    }
}

pub struct VideoRuntime {
    backend: Option<VideoBackend>,
    pub tex: TextureHandle,
    pub width: u16,
    pub height: u16,
    pub fps: f32,
    pub playing: bool,
    pub fullscreen: bool,
    pub frames_shown: u32,
    accum: f32,
    pub status: StackStr<64>,
}

impl VideoRuntime {
    pub const fn new() -> Self {
        Self {
            backend: None,
            tex: TextureHandle::INVALID,
            width: 0,
            height: 0,
            fps: 20.0,
            playing: false,
            fullscreen: false,
            frames_shown: 0,
            accum: 0.0,
            status: StackStr::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.backend.is_some()
    }

    pub fn stop(&mut self) {
        self.backend = None;
        self.playing = false;
        self.frames_shown = 0;
        self.accum = 0.0;
        Sound::stop_stream();
    }

    pub fn open(&mut self, path: &str, kind: MediaKind) -> bool {
        self.stop();
        self.status.clear();
        let Ok(file) = Fs::open(path, OpenFlags::RDONLY) else {
            let _ = self.status.write_str("Falha ao abrir arquivo de video.");
            return false;
        };
        let reader = BufFileReader::new(file);
        match kind {
            MediaKind::Ps2Vid => match Ps2VidDemuxer::open(reader) {
                Ok(demux) => {
                    let hdr = demux.header();
                    if hdr.video_codec != Ps2VidCodec::Mjpeg {
                        let _ = self
                            .status
                            .write_str("Use --codec mjpeg para exibicao direta no GS.");
                        return false;
                    }
                    if let Some(fmt) = hdr.to_audsrv_fmt() {
                        let _ = Sound::init();
                        let _ = Sound::set_stream_format(fmt);
                        let _ = Sound::set_volume(90);
                    }
                    self.width = hdr.width;
                    self.height = hdr.height;
                    self.fps = hdr.fps_f32().clamp(5.0, 60.0);
                    self.backend = Some(VideoBackend::Ps2Vid(demux));
                    self.playing = true;
                    true
                }
                Err(_) => {
                    let _ = self.status.write_str("Cabecalho .ps2vid invalido.");
                    false
                }
            },
            MediaKind::Avi => match AviDemuxer::open(reader) {
                Ok(demux) => {
                    let hdr = demux.header();
                    if hdr.is_too_heavy_for_ps2() {
                        let _ = self
                            .status
                            .write_str("Codec pesado (XviD/H264): converta com rps2 cook-video!");
                        return false;
                    }
                    if let Some(fmt) = hdr.to_audsrv_fmt() {
                        let _ = Sound::init();
                        let _ = Sound::set_stream_format(fmt);
                        let _ = Sound::set_volume(90);
                    }
                    self.width = hdr.width.min(MAX_VID_W as u32) as u16;
                    self.height = hdr.height.min(MAX_VID_H as u32) as u16;
                    self.fps = hdr.fps_f32().clamp(5.0, 60.0);
                    self.backend = Some(VideoBackend::Avi(demux));
                    self.playing = true;
                    true
                }
                Err(_) => {
                    let _ = self.status.write_str("Cabecalho .avi invalido.");
                    false
                }
            },
            _ => false,
        }
    }

    pub fn step(&mut self, frame_dt: f32, scratch: &mut VideoScratch) {
        if !self.playing || self.backend.is_none() {
            return;
        }
        let frame_period = 1.0 / self.fps.max(1.0);
        self.accum += frame_dt;
        if self.accum < frame_period {
            return;
        }
        // Determine how many video frames elapsed; skip JPEG decode on intermediate frames to keep audio smooth!
        let mut frames_due = 0u32;
        while self.accum >= frame_period && frames_due < 4 {
            self.accum -= frame_period;
            frames_due += 1;
        }
        if self.accum > frame_period {
            self.accum = 0.0;
        }

        let mut remaining_video = frames_due;
        let mut steps = 0;
        while remaining_video > 0 && steps < 12 {
            steps += 1;
            let decode_this_frame = remaining_video == 1;
            let keep_going = match self.backend.as_mut() {
                Some(VideoBackend::Ps2Vid(d)) => match d.next_chunk() {
                    Ok(Some(ch)) => {
                        match ch.kind {
                            Ps2VidChunkKind::VideoMjpeg => {
                                if decode_this_frame {
                                    let n = d.read_payload(ch.size, &mut scratch.chunk).unwrap_or(0);
                                    if n > 0 {
                                        self.upload_jpeg_rgb5551(
                                            &scratch.chunk[..n],
                                            &mut scratch.rgba,
                                            &mut scratch.rgb5551,
                                        );
                                    }
                                } else {
                                    let _ = d.skip_payload(ch.size);
                                }
                                remaining_video -= 1;
                            }
                            Ps2VidChunkKind::AudioPcm16 => {
                                let n = d.read_payload(ch.size, &mut scratch.chunk).unwrap_or(0);
                                if n > 0 {
                                    let _ = Sound::feed_pcm(&scratch.chunk[..n]);
                                }
                            }
                            _ => {
                                let _ = d.skip_payload(ch.size);
                            }
                        }
                        true
                    }
                    Ok(None) => {
                        let _ = d.rewind();
                        false
                    }
                    Err(_) => false,
                },
                Some(VideoBackend::Avi(d)) => match d.next_chunk() {
                    Ok(Some(ch)) => {
                        match ch.kind {
                            AviChunkKind::Video => {
                                if decode_this_frame {
                                    let n = d.read_payload(ch.size, &mut scratch.chunk).unwrap_or(0);
                                    if n > 0 {
                                        self.upload_jpeg_rgb5551(
                                            &scratch.chunk[..n],
                                            &mut scratch.rgba,
                                            &mut scratch.rgb5551,
                                        );
                                    }
                                } else {
                                    let _ = d.skip_payload(ch.size);
                                }
                                remaining_video -= 1;
                            }
                            AviChunkKind::Audio => {
                                let n = d.read_payload(ch.size, &mut scratch.chunk).unwrap_or(0);
                                if n > 0 {
                                    let _ = Sound::feed_pcm(&scratch.chunk[..n]);
                                }
                            }
                            AviChunkKind::Other => {
                                let _ = d.skip_payload(ch.size);
                            }
                        }
                        true
                    }
                    Ok(None) => {
                        let _ = d.rewind();
                        false
                    }
                    Err(_) => false,
                },
                None => false,
            };
            if !keep_going {
                break;
            }
        }
    }

    fn upload_jpeg_rgb5551(&mut self, jpeg: &[u8], rgba: &mut [u8], rgb5551: &mut [u8]) {
        let Ok(meta) = decode_image_auto(jpeg, rgba) else {
            return;
        };
        let pixels = usize::from(meta.width) * usize::from(meta.height);
        let bytes5551 = pixels * 2;
        if bytes5551 > rgb5551.len() || pixels * 4 > rgba.len() {
            return;
        }
        // Pack RGBA8888 -> GS PSMCT16 (A1B5G5R5 little-endian) to cut VRAM & DMA bandwidth in half!
        for i in 0..pixels {
            let base = i * 4;
            let r = u16::from(rgba[base] >> 3);
            let g = u16::from(rgba[base + 1] >> 3);
            let b = u16::from(rgba[base + 2] >> 3);
            let le = (0x8000 | (b << 10) | (g << 5) | r).to_le_bytes();
            rgb5551[i * 2] = le[0];
            rgb5551[i * 2 + 1] = le[1];
        }
        if self.tex == TextureHandle::INVALID || self.width != meta.width || self.height != meta.height {
            if let Ok(handle) = try_create_rgb5551_texture("video_frame", meta.width, meta.height) {
                self.tex = handle;
                self.width = meta.width;
                self.height = meta.height;
                let _ = try_update_rgb5551_texture(handle, &rgb5551[..bytes5551]);
            }
        } else {
            let _ = try_update_rgb5551_texture(self.tex, &rgb5551[..bytes5551]);
        }
        self.frames_shown = self.frames_shown.wrapping_add(1);
    }
}
