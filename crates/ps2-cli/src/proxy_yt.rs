//! Real-time YouTube -> RustedPS2 Video Stream (`R2VS`) HTTP route handler (`/yt`, `/yt-stream`).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::proxy_http::{extract_query_param, write_html, write_plain};
pub use crate::proxy_r2vs::{
    encode_r2vs_header, encode_r2vs_packet_header, find_js_runtime, find_media_tool,
    QualityPreset, R2VS_AUDIO_CH, R2VS_AUDIO_RATE, R2VS_HTTP_HEADER, R2VS_MAGIC, R2VS_PKT_AUDIO_PCM,
    R2VS_PKT_EOF, R2VS_PKT_VIDEO_JPEG,
};
use crate::proxy_r2vs::stream_demo_r2vs;
use crate::proxy_yt_search::{
    extract_youtube_id, render_youtube_home_html, render_youtube_results_html, search_youtube,
};

/// Handles `/yt` (YouTube search/home HTML5) and `/yt-stream?v=<id>` (`R2VS` real-time video stream).
/// Returns `Ok(true)` if handled by a YouTube route, `Ok(false)` otherwise.
pub fn handle_youtube_route(stream: &mut TcpStream, path: &str) -> std::io::Result<bool> {
    let route = path.split('?').next().unwrap_or(path);
    if route == "/yt" {
        let yt_dlp_ok = find_media_tool("yt-dlp").is_some();
        let ffmpeg_ok = find_media_tool("ffmpeg").is_some();
        let q = extract_query_param(path, "q").unwrap_or_default();
        let html = if q.trim().is_empty() {
            render_youtube_home_html(yt_dlp_ok, ffmpeg_ok)
        } else {
            match search_youtube(&q) {
                Ok(items) => render_youtube_results_html(&q, &items, yt_dlp_ok, ffmpeg_ok),
                Err(err) => format!(
                    "<html><head><title>Erro YouTube</title></head><body>\
                     <h1>Erro ao buscar no YouTube</h1><p>{err}</p>\
                     <a href=\"/yt\">Tentar novamente</a></body></html>"
                ),
            }
        };
        write_html(stream, 200, html.as_bytes())?;
        return Ok(true);
    }

    if route == "/yt-stream" {
        let raw_v = extract_query_param(path, "v").unwrap_or_default();
        let Some(video_id) = extract_youtube_id(&raw_v) else {
            write_plain(stream, 400, b"ID de video YouTube invalido")?;
            return Ok(true);
        };
        let start_secs = extract_query_param(path, "t")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        let quality = QualityPreset::from_param(
            &extract_query_param(path, "q").unwrap_or_else(|| "med".to_string()),
        );
        if video_id == "demo" {
            stream_demo_r2vs(stream, start_secs, quality)?;
        } else {
            stream_youtube_r2vs(stream, &video_id, start_secs, quality)?;
        }
        return Ok(true);
    }

    Ok(false)
}

fn spawn_yt_dlp(yt_dlp: &std::path::Path, watch_url: &str) -> std::io::Result<Child> {
    let mut cmd = Command::new(yt_dlp);
    if let Some((rt_name, rt_path)) = find_js_runtime() {
        cmd.args(["--js-runtimes", &format!("{rt_name}:{}", rt_path.display())]);
    }
    cmd.args([
        "-f",
        "18/b[height<=480]/b/bv*[height<=360]/bv*/b",
        "--no-playlist",
        "--no-part",
        "--no-warnings",
        "--quiet",
        "-o",
        "-",
        watch_url,
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    // Silence stderr so normal client seek/exit never spams `[Errno 32] Broken pipe`.
    .stderr(Stdio::null())
    .spawn()
}

fn spawn_ffmpeg(
    ffmpeg: &std::path::Path,
    yt_stdout: ChildStdout,
    audio_port: u16,
    start_secs: u32,
    quality: QualityPreset,
) -> std::io::Result<Child> {
    let vf = format!(
        "scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2:black,fps={}",
        quality.width, quality.height, quality.width, quality.height, quality.fps
    );
    let mut args: Vec<String> = vec![
        "-re".into(),
        "-v".into(),
        "error".into(),
        "-probesize".into(),
        "262144".into(),
        "-analyzeduration".into(),
        "1500000".into(),
    ];
    if start_secs > 0 {
        args.push("-ss".into());
        args.push(start_secs.to_string());
    }
    args.extend([
        "-i".into(),
        "pipe:0".into(),
        "-map".into(),
        "0:v:0".into(),
        "-vf".into(),
        vf,
        "-f".into(),
        "image2pipe".into(),
        "-vcodec".into(),
        "mjpeg".into(),
        "-pix_fmt".into(),
        "yuvj420p".into(),
        "-q:v".into(),
        quality.ffmpeg_qv.into(),
        "-flush_packets".into(),
        "1".into(),
        "pipe:1".into(),
        "-map".into(),
        "0:a:0?".into(),
        "-ac".into(),
        R2VS_AUDIO_CH.to_string(),
        "-ar".into(),
        R2VS_AUDIO_RATE.to_string(),
        "-f".into(),
        "s16le".into(),
        "-flush_packets".into(),
        "1".into(),
        format!("tcp://127.0.0.1:{audio_port}"),
    ]);
    Command::new(ffmpeg)
        .args(&args)
        .stdin(Stdio::from(yt_stdout))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

fn spawn_audio_mux_thread(
    audio_listener: TcpListener,
    shared_stream: Arc<Mutex<TcpStream>>,
    stop_flag: Arc<AtomicBool>,
    frame_ms: u16,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut pcm_sock = loop {
            if stop_flag.load(Ordering::Relaxed) {
                return;
            }
            match audio_listener.accept() {
                Ok((s, _)) => break s,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(15));
                }
                Err(_) => return,
            }
        };
        let _ = pcm_sock.set_read_timeout(Some(Duration::from_millis(200)));
        let mut buf = [0u8; 2048];
        let mut fill = 0usize;
        while !stop_flag.load(Ordering::Relaxed) {
            match pcm_sock.read(&mut buf[fill..]) {
                Ok(0) => {
                    if fill > 0 {
                        let pkt =
                            encode_r2vs_packet_header(R2VS_PKT_AUDIO_PCM, frame_ms, fill as u32);
                        if let Ok(mut out) = shared_stream.lock() {
                            let _ = out.write_all(&pkt);
                            let _ = out.write_all(&buf[..fill]);
                        }
                    }
                    break;
                }
                Ok(n) => {
                    fill += n;
                    if fill >= buf.len() {
                        let pkt =
                            encode_r2vs_packet_header(R2VS_PKT_AUDIO_PCM, frame_ms, fill as u32);
                        let Ok(mut out) = shared_stream.lock() else {
                            break;
                        };
                        if out.write_all(&pkt).is_err() || out.write_all(&buf[..fill]).is_err() {
                            stop_flag.store(true, Ordering::Relaxed);
                            break;
                        }
                        fill = 0;
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => break,
            }
        }
    })
}

fn forward_mjpeg_frames(
    mut stdout: ChildStdout,
    shared_stream: &Arc<Mutex<TcpStream>>,
    stop_flag: &Arc<AtomicBool>,
    frame_ms: u16,
) -> u32 {
    let mut frames_sent = 0u32;
    let mut read_buf = [0u8; 8192];
    let mut frame = Vec::with_capacity(49_152);
    let mut in_frame = false;
    let mut prev = 0u8;

    'pipe: loop {
        if stop_flag.load(Ordering::Relaxed) {
            break;
        }
        let n = match stdout.read(&mut read_buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        for &b in &read_buf[..n] {
            if !in_frame {
                if prev == 0xFF && b == 0xD8 {
                    frame.clear();
                    frame.extend_from_slice(&[0xFF, 0xD8]);
                    in_frame = true;
                }
            } else {
                if frame.len() < 65_536 {
                    frame.push(b);
                }
                if prev == 0xFF && b == 0xD9 {
                    in_frame = false;
                    if frame.len() <= 60_000 {
                        let pkt = encode_r2vs_packet_header(
                            R2VS_PKT_VIDEO_JPEG,
                            frame_ms,
                            frame.len() as u32,
                        );
                        let Ok(mut out) = shared_stream.lock() else {
                            break 'pipe;
                        };
                        if out.write_all(&pkt).is_err() || out.write_all(&frame).is_err() {
                            break 'pipe;
                        }
                        frames_sent = frames_sent.saturating_add(1);
                    }
                    frame.clear();
                }
            }
            prev = b;
        }
    }
    frames_sent
}

/// RAII guard guaranteeing spawned `yt-dlp` / `ffmpeg` child processes are always killed and
/// reaped even on early `?` returns (client disconnect or pipe error).
struct ChildGuard(Option<Child>);

impl ChildGuard {
    fn new(child: Child) -> Self {
        Self(Some(child))
    }

    fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.0.as_mut().and_then(|c| c.stdout.take())
    }

    fn kill_and_wait(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.kill_and_wait();
    }
}

fn stream_youtube_r2vs(
    stream: &mut TcpStream,
    video_id: &str,
    start_secs: u32,
    quality: QualityPreset,
) -> std::io::Result<()> {
    let _ = stream.set_nodelay(true);
    let Some(yt_dlp) = find_media_tool("yt-dlp") else {
        return write_plain(
            stream,
            503,
            b"yt-dlp nao instalado no PC. Execute: winget install yt-dlp.yt-dlp Gyan.FFmpeg",
        );
    };
    let Some(ffmpeg) = find_media_tool("ffmpeg") else {
        return write_plain(
            stream,
            503,
            b"ffmpeg nao instalado no PC. Execute: winget install yt-dlp.yt-dlp Gyan.FFmpeg",
        );
    };

    let watch_url = format!("https://www.youtube.com/watch?v={video_id}");
    println!(
        "[yt-stream] piping {watch_url} ({}x{} @ {} FPS, q={}, t={start_secs}s, audio=24kHz)...",
        quality.width, quality.height, quality.fps, quality.name
    );

    let audio_listener = TcpListener::bind("127.0.0.1:0")?;
    let audio_port = audio_listener.local_addr()?.port();
    let _ = audio_listener.set_nonblocking(true);

    let Ok(yt_raw) = spawn_yt_dlp(&yt_dlp, &watch_url) else {
        return write_plain(stream, 502, b"Falha ao iniciar yt-dlp");
    };
    let mut yt_child = ChildGuard::new(yt_raw);
    let Some(yt_stdout) = yt_child.take_stdout() else {
        return write_plain(stream, 502, b"Falha ao abrir pipe de saida do yt-dlp");
    };
    let Ok(ff_raw) = spawn_ffmpeg(&ffmpeg, yt_stdout, audio_port, start_secs, quality) else {
        return write_plain(stream, 502, b"Falha ao iniciar ffmpeg");
    };
    let mut ff_child = ChildGuard::new(ff_raw);

    // Immediate HTTP + R2VS header lets the PS2 Cinema Player open with 0 ms TTFB.
    stream.write_all(R2VS_HTTP_HEADER)?;
    stream.write_all(&encode_r2vs_header(
        quality.width,
        quality.height,
        quality.fps,
        R2VS_AUDIO_RATE,
        R2VS_AUDIO_CH,
        1,
    ))?;
    stream.flush()?;

    let shared_stream = Arc::new(Mutex::new(stream.try_clone()?));
    let stop_flag = Arc::new(AtomicBool::new(false));
    let frame_ms = 1000 / quality.fps;
    let audio_thread = spawn_audio_mux_thread(
        audio_listener,
        Arc::clone(&shared_stream),
        Arc::clone(&stop_flag),
        frame_ms,
    );

    let frames_sent = ff_child
        .take_stdout()
        .map(|out| forward_mjpeg_frames(out, &shared_stream, &stop_flag, frame_ms))
        .unwrap_or(0);

    stop_flag.store(true, Ordering::Relaxed);
    println!("[yt-stream] ended {video_id} ({frames_sent} frames sent)");
    ff_child.kill_and_wait();
    yt_child.kill_and_wait();
    let _ = audio_thread.join();
    if let Ok(mut out) = shared_stream.lock() {
        let _ = out.write_all(&encode_r2vs_packet_header(R2VS_PKT_EOF, 0, 0));
    }
    Ok(())
}
