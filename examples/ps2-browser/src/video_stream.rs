//! Native PlayStation 2 `R2VS` (RustedPS2 Video Stream) real-time TCP cinema video + SPU2 audio player.
//!
//! Streams live Baseline JPEG video (`kind=1`) + 24 kHz 16-bit PCM audio (`kind=2`) from
//! `rps2 proxy` (`/yt-stream?v=<id>&t=<secs>&q=<low|med|high>`) into a `512x256` `PSMCT16`
//! GS VRAM slot and native `rps2-audio.irx` SPU2 AutoDMA ring buffer.

use core::fmt::Write;

use ps2::api::try_update_rgb5551_texture;
use ps2::net::{parse_url, resolve_cached, SocketAddrV4, TcpSocket};
use ps2::prelude::*;
use ps2::raw::engine::image_decode::decode_jpeg_to_gs_rgba;
use ps2::raw::formats::Align16;

use crate::browser_errors::{copy_utf8_prefix, FixedWriter};
use crate::video_audio::VideoAudioEngine;
use crate::video_demux::demux_r2vs_rx_buf;
use crate::video_hud::render_video_cinema;
use crate::video_url::{find_crlfcrlf, pack_tight_rgba_to_slot16, query_param};

pub use crate::video_url::{resolve_youtube_portal_url, resolve_youtube_stream_url, VideoQuality};

const MAX_RX_BUF: usize = 98_304;
const VIDEO_SLOT_W: u16 = 512;
const VIDEO_SLOT_H: u16 = 256;

struct VideoScratch {
    rx_buf: [u8; MAX_RX_BUF],
    rx_len: usize,
    rgba: [u8; (VIDEO_SLOT_W as usize) * (VIDEO_SLOT_H as usize) * 4],
    u16_tex: Align16<[u8; (VIDEO_SLOT_W as usize) * (VIDEO_SLOT_H as usize) * 2]>,
}

static VIDEO_SCRATCH: StaticCell<VideoScratch> = StaticCell::new(VideoScratch {
    rx_buf: [0; MAX_RX_BUF],
    rx_len: 0,
    rgba: [0; (VIDEO_SLOT_W as usize) * (VIDEO_SLOT_H as usize) * 4],
    u16_tex: Align16::new([0; (VIDEO_SLOT_W as usize) * (VIDEO_SLOT_H as usize) * 2]),
});

pub struct VideoStreamPlayer {
    sock: Option<TcpSocket>,
    pub tex: Option<TextureHandle>,
    pub audio: VideoAudioEngine,
    pub active: bool,
    pub paused: bool,
    pub ended: bool,
    pub show_hud: bool,
    pub hud_timer: f32,
    pub width: u16,
    pub height: u16,
    pub target_fps: u16,
    pub quality: VideoQuality,
    pub seek_base_secs: u32,
    pub duration_secs: u32,
    pub frames_decoded: u32,
    pub bytes_received: u32,
    pub elapsed_secs: f32,
    pub proxy_base: [u8; 160],
    pub proxy_base_len: usize,
    pub video_id: [u8; 16],
    pub video_id_len: usize,
    pub title: [u8; 96],
    pub title_len: usize,
    pub osd: [u8; 64],
    pub osd_len: usize,
    pub osd_timer: f32,
    pub error_msg: [u8; 160],
    pub error_len: usize,
}

impl VideoStreamPlayer {
    pub const fn new() -> Self {
        Self {
            sock: None,
            tex: None,
            audio: VideoAudioEngine::new(),
            active: false,
            paused: false,
            ended: false,
            show_hud: true,
            hud_timer: 4.5,
            width: 320,
            height: 180,
            target_fps: 15,
            quality: VideoQuality::Med,
            seek_base_secs: 0,
            duration_secs: 0,
            frames_decoded: 0,
            bytes_received: 0,
            elapsed_secs: 0.0,
            proxy_base: [0; 160],
            proxy_base_len: 0,
            video_id: [0; 16],
            video_id_len: 0,
            title: [0; 96],
            title_len: 0,
            osd: [0; 64],
            osd_len: 0,
            osd_timer: 0.0,
            error_msg: [0; 160],
            error_len: 0,
        }
    }

    pub fn stop(&mut self) {
        self.sock = None;
        self.audio.stop();
        self.active = false;
        self.paused = false;
        self.ended = false;
        self.error_len = 0;
        self.osd_timer = 0.0;
        VIDEO_SCRATCH.with(|sc| sc.rx_len = 0);
    }

    pub fn title_str(&self) -> &str {
        core::str::from_utf8(&self.title[..self.title_len]).unwrap_or("Video YouTube PS2")
    }

    pub fn osd_str(&self) -> &str {
        core::str::from_utf8(&self.osd[..self.osd_len]).unwrap_or("")
    }

    pub fn current_pos_secs(&self) -> u32 {
        let played = if self.frames_decoded > 0 {
            self.elapsed_secs as u32
        } else {
            0
        };
        let pos = self.seek_base_secs.saturating_add(played);
        if self.duration_secs > 0 {
            pos.min(self.duration_secs)
        } else {
            pos
        }
    }

    fn set_error(&mut self, msg: &str) {
        self.error_len = copy_utf8_prefix(msg, &mut self.error_msg);
    }

    fn show_osd(&mut self, args: core::fmt::Arguments<'_>) {
        self.osd_len = 0;
        let _ = Write::write_fmt(&mut FixedWriter(&mut self.osd, &mut self.osd_len), args);
        self.osd_timer = 2.6;
        self.show_hud = true;
        self.hud_timer = 4.5;
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        self.audio.set_paused(self.paused);
        self.show_hud = true;
        self.hud_timer = 4.5;
    }

    pub fn adjust_volume(&mut self, delta: i32) {
        self.audio.adjust_volume(delta);
        let vol = self.audio.volume;
        self.show_osd(format_args!("VOLUME SPU2: {vol}%"));
    }

    pub fn seek_relative(&mut self, delta_secs: i32) {
        if self.video_id_len == 0 || self.proxy_base_len == 0 {
            return;
        }
        let cur = self.current_pos_secs() as i64;
        let mut target = (cur + i64::from(delta_secs)).max(0) as u32;
        if self.duration_secs > 5 {
            target = target.min(self.duration_secs.saturating_sub(3));
        }
        let dir = if delta_secs >= 0 { "AVANCANDO" } else { "VOLTANDO" };
        self.show_osd(format_args!("{dir} PARA {:02}:{:02}...", target / 60, target % 60));
        self.reconnect_at(target, self.quality);
    }

    pub fn cycle_quality(&mut self) {
        if self.video_id_len == 0 || self.proxy_base_len == 0 {
            return;
        }
        let cur = self.current_pos_secs();
        let next_q = self.quality.next();
        self.show_osd(format_args!("QUALIDADE: {}...", next_q.label()));
        self.reconnect_at(cur, next_q);
    }

    fn reconnect_at(&mut self, start_secs: u32, quality: VideoQuality) {
        let Some(tex) = self.tex else {
            return;
        };
        let mut url_buf = [0u8; 256];
        let mut ulen = 0usize;
        let base = core::str::from_utf8(&self.proxy_base[..self.proxy_base_len]).unwrap_or("");
        let vid = core::str::from_utf8(&self.video_id[..self.video_id_len]).unwrap_or("");
        let _ = write!(
            FixedWriter(&mut url_buf, &mut ulen),
            "{base}/yt-stream?v={vid}&t={start_secs}&q={}",
            quality.param()
        );
        if self.duration_secs > 0 {
            let _ = write!(FixedWriter(&mut url_buf, &mut ulen), "&d={}", self.duration_secs);
        }
        let mut title_copy = [0u8; 96];
        let tlen = self.title_len;
        title_copy[..tlen].copy_from_slice(&self.title[..tlen]);
        let title = core::str::from_utf8(&title_copy[..tlen]).unwrap_or("Video YouTube PS2");
        let stream_url = core::str::from_utf8(&url_buf[..ulen]).unwrap_or("");
        let _ = self.open_stream(stream_url, title, tex, true);
    }

    /// Connects to an `R2VS` HTTP video stream (`http://<proxy>/yt-stream?v=<id>`) and reads its header.
    pub fn start(&mut self, stream_url: &str, title: &str, tex: TextureHandle) -> Result<(), ()> {
        self.open_stream(stream_url, title, tex, false)
    }

    fn open_stream(
        &mut self,
        stream_url: &str,
        title: &str,
        tex: TextureHandle,
        preserve_osd: bool,
    ) -> Result<(), ()> {
        let saved_osd = (self.osd, self.osd_len, self.osd_timer);
        self.stop();
        if preserve_osd {
            (self.osd, self.osd_len, self.osd_timer) = saved_osd;
        }
        self.tex = Some(tex);
        self.title_len = copy_utf8_prefix(title, &mut self.title);
        self.frames_decoded = 0;
        self.bytes_received = 0;
        self.elapsed_secs = 0.0;
        self.show_hud = true;
        self.hud_timer = 4.5;

        self.parse_stream_params(stream_url, preserve_osd);
        let mut sock = self.connect_and_request(stream_url)?;
        VIDEO_SCRATCH.with(|sc| {
            let body_start = self.read_r2vs_handshake(&mut sock, sc)?;
            self.parse_r2vs_header(sc, body_start)?;

            let consumed = body_start + 16;
            let rem = sc.rx_len - consumed;
            sc.rx_buf.copy_within(consumed..sc.rx_len, 0);
            sc.rx_len = rem;
            Ok(())
        })?;

        self.sock = Some(sock);
        self.active = true;
        Ok(())
    }

    fn parse_stream_params(&mut self, stream_url: &str, preserve_osd: bool) {
        if let Some(idx) = stream_url.find("/yt-stream") {
            self.proxy_base_len = copy_utf8_prefix(&stream_url[..idx], &mut self.proxy_base);
        }
        if let Some(vid) = query_param(stream_url, "v") {
            self.video_id_len = copy_utf8_prefix(vid, &mut self.video_id);
        }
        self.seek_base_secs = query_param(stream_url, "t")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        if let Some(d) = query_param(stream_url, "d").and_then(|s| s.parse::<u32>().ok()) {
            self.duration_secs = d;
        } else if !preserve_osd {
            self.duration_secs = 0;
        }
        self.quality = query_param(stream_url, "q")
            .map(VideoQuality::from_param)
            .unwrap_or(VideoQuality::Med);
    }

    fn connect_and_request(&mut self, stream_url: &str) -> Result<TcpSocket, ()> {
        let Ok(parsed) = parse_url(stream_url) else {
            self.set_error("URL de stream R2VS invalida");
            return Err(());
        };
        let Ok(ip) = resolve_cached(parsed.host) else {
            self.set_error("Nao foi possivel resolver IP do rps2 proxy");
            return Err(());
        };
        let Ok(mut sock) = TcpSocket::connect(SocketAddrV4::new(ip, parsed.port)) else {
            self.set_error("rps2 proxy offline! Rode no PC: rps2 proxy --port 8080");
            return Err(());
        };
        let mut req = [0u8; 384];
        let mut rlen = 0usize;
        let _ = write!(
            FixedWriter(&mut req, &mut rlen),
            "GET {} HTTP/1.1\r\nHost: {}:{}\r\nUser-Agent: RustedPS2-Video/1.1\r\nConnection: close\r\n\r\n",
            parsed.path,
            parsed.host,
            parsed.port,
        );
        if sock.send(&req[..rlen]).is_err() {
            self.set_error("Falha ao enviar requisicao de video");
            return Err(());
        }
        Ok(sock)
    }

    fn read_r2vs_handshake(&mut self, sock: &mut TcpSocket, sc: &mut VideoScratch) -> Result<usize, ()> {
        sc.rx_len = 0;
        let mut hdr_end: Option<usize> = None;
        for _ in 0..40 {
            if sc.rx_len >= MAX_RX_BUF {
                break;
            }
            match sock.recv_timeout(&mut sc.rx_buf[sc.rx_len..], 350) {
                Ok(0) => break,
                Ok(n) => {
                    sc.rx_len += n;
                    if hdr_end.is_none() {
                        hdr_end = find_crlfcrlf(&sc.rx_buf[..sc.rx_len]);
                    }
                    if let Some(end) = hdr_end {
                        if sc.rx_len >= end + 16 {
                            break;
                        }
                    }
                }
                Err(_) => continue,
            }
        }
        let Some(body_start) = hdr_end else {
            self.set_error("Tempo esgotado aguardando inicio do video (verifique rps2 proxy)");
            return Err(());
        };
        let status_line = core::str::from_utf8(&sc.rx_buf[..body_start.min(64)]).unwrap_or("");
        if !status_line.contains(" 200 ") {
            let err_body = core::str::from_utf8(&sc.rx_buf[body_start..sc.rx_len])
                .unwrap_or("Erro HTTP no servidor de video");
            self.set_error(err_body.trim());
            return Err(());
        }
        Ok(body_start)
    }

    fn parse_r2vs_header(&mut self, sc: &VideoScratch, body_start: usize) -> Result<(), ()> {
        if sc.rx_len < body_start + 16 || &sc.rx_buf[body_start..body_start + 4] != b"R2VS" {
            self.set_error("Cabecalho de video R2VS invalido");
            return Err(());
        }
        let h = &sc.rx_buf[body_start..body_start + 16];
        let w = u16::from_le_bytes([h[4], h[5]]);
        let ht = u16::from_le_bytes([h[6], h[7]]);
        let fps = u16::from_le_bytes([h[8], h[9]]).max(1);
        let audio_rate = u16::from_le_bytes([h[10], h[11]]);
        let audio_ch = u16::from_le_bytes([h[12], h[13]]);
        if w == 0 || ht == 0 || w > VIDEO_SLOT_W || ht > VIDEO_SLOT_H {
            self.set_error("Dimensoes de stream R2VS nao suportadas");
            return Err(());
        }
        self.width = w;
        self.height = ht;
        self.target_fps = fps;
        if audio_rate > 0 && audio_ch > 0 {
            self.audio.prepare(audio_rate, audio_ch);
        }
        Ok(())
    }

    /// Reads incoming TCP packets, feeds SPU2 audio immediately, and decodes at most ONE video frame per tick.
    pub fn pump(&mut self, delta: f32) {
        if !self.active {
            return;
        }
        if self.osd_timer > 0.0 {
            self.osd_timer = (self.osd_timer - delta).max(0.0);
        }
        if self.show_hud && !self.paused && !self.ended && self.frames_decoded > 0 {
            self.hud_timer -= delta;
            if self.hud_timer <= 0.0 {
                self.show_hud = false;
            }
        }
        if self.paused || self.ended {
            return;
        }
        if self.frames_decoded > 0 {
            self.elapsed_secs += delta;
        }

        let Some(mut sock) = self.sock.take() else {
            self.ended = true;
            return;
        };
        let mut keep_sock = true;
        VIDEO_SCRATCH.with(|sc| {
            for iter in 0..8 {
                if sc.rx_len >= MAX_RX_BUF {
                    break;
                }
                let space = (MAX_RX_BUF - sc.rx_len).min(16_384);
                let timeout_ms = if iter == 0 && sc.rx_len < 4096 { 2 } else { 0 };
                match sock.recv_timeout(&mut sc.rx_buf[sc.rx_len..sc.rx_len + space], timeout_ms) {
                    Ok(0) => {
                        self.ended = true;
                        keep_sock = false;
                        self.audio.stop();
                        return;
                    }
                    Ok(n) => {
                        sc.rx_len += n;
                        self.bytes_received = self.bytes_received.saturating_add(n as u32);
                    }
                    Err(_) => break,
                }
            }

            let demux = demux_r2vs_rx_buf(&mut sc.rx_buf, sc.rx_len, MAX_RX_BUF, &mut self.audio);
            if demux.overflow_err {
                self.set_error("Pacote R2VS excedeu buffer");
                self.ended = true;
                keep_sock = false;
                self.audio.stop();
                return;
            }

            if let Some((v_start, v_len)) = demux.video_slice {
                if let Some(tex) = self.tex {
                    let jpeg = &sc.rx_buf[v_start..v_start + v_len];
                    if let Ok(meta) = decode_jpeg_to_gs_rgba(jpeg, &mut sc.rgba) {
                        let dw = meta.width.min(VIDEO_SLOT_W);
                        let dh = meta.height.min(VIDEO_SLOT_H);
                        self.width = dw;
                        self.height = dh;
                        pack_tight_rgba_to_slot16(&sc.rgba, dw, dh, VIDEO_SLOT_W, sc.u16_tex.get_mut());
                        let _ = try_update_rgb5551_texture(tex, sc.u16_tex.get());
                        self.frames_decoded = self.frames_decoded.saturating_add(1);
                    }
                }
            }

            if demux.consumed > 0 {
                let rem = sc.rx_len - demux.consumed;
                sc.rx_buf.copy_within(demux.consumed..sc.rx_len, 0);
                sc.rx_len = rem;
            }

            // Immediately drain any TCP bytes that arrived while decoding JPEG so SMAP RX never stalls.
            if !demux.hit_eof && sc.rx_len < MAX_RX_BUF {
                let space = (MAX_RX_BUF - sc.rx_len).min(16_384);
                if let Ok(n) = sock.recv_timeout(&mut sc.rx_buf[sc.rx_len..sc.rx_len + space], 0) {
                    if n > 0 {
                        sc.rx_len += n;
                        self.bytes_received = self.bytes_received.saturating_add(n as u32);
                    }
                }
            }

            if demux.hit_eof {
                self.ended = true;
                keep_sock = false;
                self.audio.stop();
            }
        });
        if keep_sock {
            self.sock = Some(sock);
        }
    }

    pub fn render(&self, w: f32, h: f32) {
        render_video_cinema(self, w, h);
    }
}
