//! Binary `R2VS` (RustedPS2 Video Stream) wire format, quality presets, host media tool
//! discovery (`yt-dlp`, `ffmpeg`, `node`/`deno`), and built-in real-time Demo A/V generator.

use std::env;
use std::io::{Cursor, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, RgbImage};

pub const R2VS_MAGIC: [u8; 4] = *b"R2VS";
pub const R2VS_PKT_EOF: u8 = 0;
pub const R2VS_PKT_VIDEO_JPEG: u8 = 1;
pub const R2VS_PKT_AUDIO_PCM: u8 = 2;
pub const R2VS_AUDIO_RATE: u16 = 24_000;
pub const R2VS_AUDIO_CH: u16 = 1;
pub const R2VS_HTTP_HEADER: &[u8] =
    b"HTTP/1.1 200 OK\r\nContent-Type: application/x-rps2-video\r\nConnection: close\r\n\r\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QualityPreset {
    pub name: &'static str,
    pub width: u16,
    pub height: u16,
    pub fps: u16,
    pub ffmpeg_qv: &'static str,
    pub jpeg_q: u8,
}

impl QualityPreset {
    pub fn from_param(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "low" | "144p" => Self {
                name: "low",
                width: 256,
                height: 144,
                fps: 15,
                ffmpeg_qv: "9",
                jpeg_q: 62,
            },
            "high" | "216p" => Self {
                name: "high",
                width: 384,
                height: 216,
                fps: 15,
                ffmpeg_qv: "6",
                jpeg_q: 76,
            },
            _ => Self {
                name: "med",
                width: 320,
                height: 180,
                fps: 15,
                ffmpeg_qv: "7",
                jpeg_q: 70,
            },
        }
    }
}

pub fn encode_r2vs_header(
    width: u16,
    height: u16,
    fps: u16,
    audio_rate: u16,
    audio_ch: u16,
    flags: u16,
) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&R2VS_MAGIC);
    out[4..6].copy_from_slice(&width.to_le_bytes());
    out[6..8].copy_from_slice(&height.to_le_bytes());
    out[8..10].copy_from_slice(&fps.to_le_bytes());
    out[10..12].copy_from_slice(&audio_rate.to_le_bytes());
    out[12..14].copy_from_slice(&audio_ch.to_le_bytes());
    out[14..16].copy_from_slice(&flags.to_le_bytes());
    out
}

pub fn encode_r2vs_packet_header(kind: u8, pts_ms: u16, payload_len: u32) -> [u8; 8] {
    let mut out = [0u8; 8];
    out[0] = kind;
    out[1] = 0;
    out[2..4].copy_from_slice(&pts_ms.to_le_bytes());
    out[4..8].copy_from_slice(&payload_len.to_le_bytes());
    out
}

/// Locates `yt-dlp`, `ffmpeg`, or a JS runtime in `PATH` or common Windows/WinGet folders.
pub fn find_media_tool(name: &str) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };

    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let candidate = dir.join(&exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let mut extra_dirs = vec![
        PathBuf::from("toolchains/bin"),
        PathBuf::from("C:\\ffmpeg\\bin"),
        PathBuf::from("C:\\Program Files\\nodejs"),
        PathBuf::from("C:\\ProgramData\\chocolatey\\bin"),
    ];
    if let Ok(local) = env::var("LOCALAPPDATA") {
        extra_dirs.push(PathBuf::from(&local).join("Programs\\nodejs"));
        extra_dirs.push(PathBuf::from(&local).join("Microsoft\\WinGet\\Links"));
        let pkgs = PathBuf::from(&local).join("Microsoft\\WinGet\\Packages");
        if let Ok(entries) = std::fs::read_dir(pkgs) {
            for ent in entries.flatten() {
                let p = ent.path();
                if p.is_dir() {
                    if let Some(found) = find_exe_recursive(&p, &exe_name, 3) {
                        return Some(found);
                    }
                }
            }
        }
    }
    if let Ok(profile) = env::var("USERPROFILE") {
        extra_dirs.push(PathBuf::from(profile).join("scoop\\shims"));
    }

    extra_dirs
        .into_iter()
        .map(|d| d.join(&exe_name))
        .find(|c| c.is_file())
}

fn find_exe_recursive(dir: &Path, exe_name: &str, depth: usize) -> Option<PathBuf> {
    if depth == 0 {
        return None;
    }
    let candidate = dir.join(exe_name);
    if candidate.is_file() {
        return Some(candidate);
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for ent in entries.flatten() {
        let p = ent.path();
        if p.is_dir() {
            if let Some(found) = find_exe_recursive(&p, exe_name, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

/// Finds an installed JavaScript runtime (`deno`, `node`, `bun`, `quickjs`) for `yt-dlp` EJS.
pub fn find_js_runtime() -> Option<(&'static str, PathBuf)> {
    ["deno", "node", "bun", "quickjs"]
        .into_iter()
        .find_map(|rt| find_media_tool(rt).map(|p| (rt, p)))
}

/// Streams a procedural 40-second A/V demo (animation + 24 kHz mono melody) over `R2VS`.
pub fn stream_demo_r2vs(
    stream: &mut TcpStream,
    start_secs: u32,
    quality: QualityPreset,
) -> std::io::Result<()> {
    let _ = stream.set_nodelay(true);
    let (w, h, fps) = (quality.width, quality.height, quality.fps);
    let frame_ms = 1000 / fps;
    let hdr = encode_r2vs_header(w, h, fps, R2VS_AUDIO_RATE, R2VS_AUDIO_CH, 1);

    stream.write_all(R2VS_HTTP_HEADER)?;
    stream.write_all(&hdr)?;
    stream.flush()?;

    let start_frame = start_secs.saturating_mul(u32::from(fps)).min(585);
    let samples_per_frame = (usize::from(R2VS_AUDIO_RATE) / usize::from(fps)).max(1);
    let mut pcm_bytes = vec![0u8; samples_per_frame * 2];
    let mut img = RgbImage::new(u32::from(w), u32::from(h));
    let mut jpeg = Vec::with_capacity(32_768);
    let mut sample_idx = (start_secs as u64).saturating_mul(u64::from(R2VS_AUDIO_RATE));
    const NOTES_HZ: [f32; 8] = [261.63, 329.63, 392.00, 523.25, 392.00, 329.63, 293.66, 392.00];

    for frame in start_frame..600u32 {
        let t0 = Instant::now();
        render_demo_frame(&mut img, w, h, frame);
        jpeg.clear();
        let mut enc = JpegEncoder::new_with_quality(Cursor::new(&mut jpeg), quality.jpeg_q);
        if enc
            .encode(img.as_raw(), u32::from(w), u32::from(h), ExtendedColorType::Rgb8)
            .is_err()
        {
            break;
        }
        let pkt = encode_r2vs_packet_header(R2VS_PKT_VIDEO_JPEG, frame_ms, jpeg.len() as u32);
        if stream.write_all(&pkt).is_err() || stream.write_all(&jpeg).is_err() {
            return Ok(());
        }

        let note_hz = NOTES_HZ[((frame / 6) as usize) % NOTES_HZ.len()];
        for i in 0..samples_per_frame {
            let t = (sample_idx as f32) / f32::from(R2VS_AUDIO_RATE);
            let s = (t * note_hz * core::f32::consts::TAU).sin() * 9000.0;
            let b = (s as i16).to_le_bytes();
            pcm_bytes[i * 2] = b[0];
            pcm_bytes[i * 2 + 1] = b[1];
            sample_idx += 1;
        }
        let apkt = encode_r2vs_packet_header(R2VS_PKT_AUDIO_PCM, frame_ms, pcm_bytes.len() as u32);
        if stream.write_all(&apkt).is_err() || stream.write_all(&pcm_bytes).is_err() {
            return Ok(());
        }

        let elapsed = t0.elapsed();
        let target = Duration::from_millis(u64::from(frame_ms));
        if elapsed < target {
            thread::sleep(target - elapsed);
        }
    }
    let _ = stream.write_all(&encode_r2vs_packet_header(R2VS_PKT_EOF, 0, 0));
    Ok(())
}

fn render_demo_frame(img: &mut RgbImage, w: u16, h: u16, frame: u32) {
    let phase = (frame * 6) as i32;
    let bx = (((frame * 7) % (u32::from(w).saturating_sub(48).max(1))) as i32) + 24;
    let by = (((frame * 5) % (u32::from(h).saturating_sub(40).max(1))) as i32) + 20;
    for y in 0..u32::from(h) {
        for x in 0..u32::from(w) {
            let dx = (x as i32) - bx;
            let dy = (y as i32) - by;
            let rgb = if dx * dx + dy * dy < 18 * 18 {
                [255u8, 224u8, 64u8]
            } else {
                [
                    (((x as i32 + phase) & 255) as u8) / 2 + 24,
                    (((y as i32 * 2 + phase / 2) & 255) as u8) / 2 + 20,
                    ((((x + y) as i32 + phase) & 255) as u8) / 2 + 64,
                ]
            };
            img.put_pixel(x, y, image::Rgb(rgb));
        }
    }
}
