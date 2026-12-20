//! `rps2 cook-video`: transcodes any `.mp4`/`.mkv`/`.avi`/`.webm` into a PS2-ready `.ps2vid`
//! (interleaved MJPEG or IPU MPEG-2 video + 48 kHz PCM16 audio) using `ffmpeg` on the host PC.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::process::Command;

use ps2_io::pss::{Ps2VidChunkKind, Ps2VidCodec, Ps2VidHeader};

fn parse_size(raw: &str) -> Result<(u16, u16), String> {
    let (w_s, h_s) = raw
        .split_once('x')
        .or_else(|| raw.split_once('X'))
        .ok_or_else(|| format!("invalid --size '{raw}' (expected WxH, e.g. 320x240)"))?;
    let w: u16 = w_s.parse().map_err(|_| format!("invalid width in '{raw}'"))?;
    let h: u16 = h_s.parse().map_err(|_| format!("invalid height in '{raw}'"))?;
    if w < 16 || h < 16 || w > 640 || h > 480 {
        return Err(format!("size {w}x{h} out of PS2 range (16..=640 x 16..=480)"));
    }
    Ok((w, h))
}

fn write_chunk<W: Write>(
    out: &mut W,
    kind: Ps2VidChunkKind,
    pts_ms: u32,
    payload: &[u8],
) -> Result<(), String> {
    out.write_all(&kind.to_tag())
        .and_then(|()| out.write_all(&(payload.len() as u32).to_le_bytes()))
        .and_then(|()| out.write_all(&pts_ms.to_le_bytes()))
        .and_then(|()| out.write_all(payload))
        .map_err(|e| format!("failed writing .ps2vid chunk: {e}"))
}

pub fn run_cook_video(
    input: &Path,
    output: &Path,
    fps: u32,
    size: &str,
    codec_str: &str,
) -> Result<String, String> {
    if !input.exists() {
        return Err(format!("input video '{}' not found", input.display()));
    }
    let (width, height) = parse_size(size)?;
    let fps = fps.clamp(10, 60);
    let codec = match codec_str.to_ascii_lowercase().as_str() {
        "mjpeg" | "jpg" => Ps2VidCodec::Mjpeg,
        "mpeg2" | "ipu" | "m2v" => Ps2VidCodec::Mpeg2Ipu,
        other => {
            return Err(format!(
                "unsupported --codec '{other}' (expected 'mjpeg' or 'mpeg2')"
            ));
        }
    };

    let tmp_dir = std::env::temp_dir().join(format!("rps2_cook_video_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("failed creating temp dir: {e}"))?;

    let sample_rate: u32 = 24_000;
    let audio_channels: u8 = 2;
    let pcm_path = tmp_dir.join("audio.pcm");

    // 1. Extract 24 kHz stereo 16-bit LE PCM audio (half the SIF/SPU2 bandwidth, smooth playback)
    let pcm_status = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-i"])
        .arg(input)
        .args([
            "-vn",
            "-acodec",
            "pcm_s16le",
            "-ar",
            "24000",
            "-ac",
            "2",
            "-f",
            "s16le",
        ])
        .arg(&pcm_path)
        .status()
        .map_err(|e| format!("failed to run ffmpeg (is ffmpeg installed in PATH?): {e}"))?;
    let pcm_bytes = if pcm_status.success() {
        fs::read(&pcm_path).unwrap_or_default()
    } else {
        Vec::new()
    };

    let scale_filter = format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2"
    );

    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("failed creating output dir: {e}"))?;
        }
    }

    let result = match codec {
        Ps2VidCodec::Mjpeg => {
            let frames_pattern = tmp_dir.join("f_%06d.jpg");
            let status = Command::new("ffmpeg")
                .args(["-y", "-v", "error", "-i"])
                .arg(input)
                .args(["-an", "-vf", &scale_filter, "-r", &fps.to_string(), "-q:v", "6"])
                .arg(&frames_pattern)
                .status()
                .map_err(|e| format!("ffmpeg video transcode failed: {e}"))?;
            if !status.success() {
                return Err("ffmpeg failed extracting MJPEG frames".into());
            }

            let mut frames: Vec<_> = fs::read_dir(&tmp_dir)
                .map_err(|e| format!("failed reading temp frames: {e}"))?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("jpg"))
                .collect();
            frames.sort();
            if frames.is_empty() {
                return Err("ffmpeg produced 0 video frames".into());
            }

            let total_frames = frames.len() as u32;
            let duration_ms = ((u64::from(total_frames) * 1000) / u64::from(fps)) as u32;
            let has_audio = !pcm_bytes.is_empty();
            let hdr = Ps2VidHeader {
                version: 1,
                video_codec: Ps2VidCodec::Mjpeg,
                audio_channels: if has_audio { audio_channels } else { 0 },
                width,
                height,
                fps_num: fps,
                fps_den: 1,
                sample_rate: if has_audio { sample_rate } else { 0 },
                total_frames,
                duration_ms,
            };

            let mut out = BufWriter::new(
                File::create(output).map_err(|e| format!("failed creating output: {e}"))?,
            );
            out.write_all(&hdr.encode())
                .map_err(|e| format!("failed writing header: {e}"))?;

            let bytes_per_sec = (sample_rate as usize) * usize::from(audio_channels) * 2;
            let bytes_per_frame = (bytes_per_sec / (fps as usize)) & !3;
            let mut audio_off = 0usize;

            for (idx, frame_path) in frames.iter().enumerate() {
                let pts_ms = ((idx as u64 * 1000) / u64::from(fps)) as u32;
                let jpg = fs::read(frame_path)
                    .map_err(|e| format!("failed reading frame {}: {e}", frame_path.display()))?;
                write_chunk(&mut out, Ps2VidChunkKind::VideoMjpeg, pts_ms, &jpg)?;
                if has_audio && audio_off < pcm_bytes.len() {
                    let end = (audio_off + bytes_per_frame).min(pcm_bytes.len());
                    write_chunk(&mut out, Ps2VidChunkKind::AudioPcm16, pts_ms, &pcm_bytes[audio_off..end])?;
                    audio_off = end;
                }
            }
            out.flush().map_err(|e| format!("failed flushing output: {e}"))?;
            let out_kb = fs::metadata(output).map(|m| m.len() / 1024).unwrap_or(0);
            Ok(format!(
                "Cooked {} ({}x{} @ {} fps, MJPEG, {} frames, {} KB)",
                output.display(),
                width,
                height,
                fps,
                total_frames,
                out_kb
            ))
        }
        Ps2VidCodec::Mpeg2Ipu => {
            let m2v_path = tmp_dir.join("video.m2v");
            let status = Command::new("ffmpeg")
                .args(["-y", "-v", "error", "-i"])
                .arg(input)
                .args([
                    "-an",
                    "-vf",
                    &scale_filter,
                    "-r",
                    &fps.to_string(),
                    "-c:v",
                    "mpeg2video",
                    "-b:v",
                    "2500k",
                    "-bf",
                    "0",
                    "-f",
                    "mpeg2video",
                ])
                .arg(&m2v_path)
                .status()
                .map_err(|e| format!("ffmpeg MPEG-2 transcode failed: {e}"))?;
            if !status.success() {
                return Err("ffmpeg failed encoding MPEG-2 elementary stream".into());
            }
            let m2v = fs::read(&m2v_path).map_err(|e| format!("failed reading m2v: {e}"))?;
            let has_audio = !pcm_bytes.is_empty();
            let duration_ms = if has_audio {
                let bps = (sample_rate as u64) * u64::from(audio_channels) * 2;
                ((pcm_bytes.len() as u64 * 1000) / bps.max(1)) as u32
            } else {
                0
            };
            let total_frames = ((u64::from(duration_ms) * u64::from(fps)) / 1000) as u32;
            let hdr = Ps2VidHeader {
                version: 1,
                video_codec: Ps2VidCodec::Mpeg2Ipu,
                audio_channels: if has_audio { audio_channels } else { 0 },
                width,
                height,
                fps_num: fps,
                fps_den: 1,
                sample_rate: if has_audio { sample_rate } else { 0 },
                total_frames,
                duration_ms,
            };
            let mut out = BufWriter::new(
                File::create(output).map_err(|e| format!("failed creating output: {e}"))?,
            );
            out.write_all(&hdr.encode())
                .map_err(|e| format!("failed writing header: {e}"))?;

            let mut v_off = 0usize;
            let mut a_off = 0usize;
            let mut chunk_idx = 0u32;
            while v_off < m2v.len() || a_off < pcm_bytes.len() {
                let pts_ms = chunk_idx * 100;
                if v_off < m2v.len() {
                    let end = (v_off + 32_768).min(m2v.len());
                    write_chunk(&mut out, Ps2VidChunkKind::VideoMpeg2, pts_ms, &m2v[v_off..end])?;
                    v_off = end;
                }
                if a_off < pcm_bytes.len() {
                    let end = (a_off + 19_200).min(pcm_bytes.len());
                    write_chunk(&mut out, Ps2VidChunkKind::AudioPcm16, pts_ms, &pcm_bytes[a_off..end])?;
                    a_off = end;
                }
                chunk_idx += 1;
            }
            out.flush().map_err(|e| format!("failed flushing output: {e}"))?;
            let out_kb = fs::metadata(output).map(|m| m.len() / 1024).unwrap_or(0);
            Ok(format!(
                "Cooked {} ({}x{} @ {} fps, MPEG-2 IPU, {} KB)",
                output.display(),
                width,
                height,
                fps,
                out_kb
            ))
        }
    };

    let _ = fs::remove_dir_all(&tmp_dir);
    result
}
