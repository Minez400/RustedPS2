//! Application state, chat buffer, TCP framing, Ed25519 challenge-response, and E2EE messaging.

use crate::crypto::{
    clip_utf8, derive_auth_seed, derive_room_key, hex_decode, hex_encode, open_chat_msg,
    seal_chat_msg, sign_login_challenge, Text,
};
use crate::osk::Osk;
use crate::vault::{load_profile, save_profile, Profile};
use ps2::net::{NetError, TcpSocket};
use ps2::prelude::*;
use ps2_tls::rng::TlsRng;

pub const LOG_CAP: usize = 64;
pub const VISIBLE_ROWS: usize = 14;
pub const ONLINE_CAP: usize = 12;
pub const RX_CAP: usize = 1536;
const DEFAULT_ROOM: &str = "#geral";
const DEFAULT_ROOM_KEY: &str = "rustedps2";

#[derive(Clone, Copy)]
pub struct Line {
    pub user: Text<16>,
    pub text: Text<72>,
    pub kind: LineKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    System,
    Mine,
    Other,
    BadKey,
    Continuation,
}

impl Line {
    const EMPTY: Self = Self {
        user: Text::empty(),
        text: Text::empty(),
        kind: LineKind::System,
    };
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Setup,
    Connecting,
    AuthWait,
    Chat,
}

pub struct Chat {
    pub lines: [Line; LOG_CAP],
    pub count: usize,
    pub scroll: usize,
    pub online_users: [Text<16>; ONLINE_CAP],
    pub online_count: usize,
    pub rx: [u8; RX_CAP],
    pub rx_len: usize,
}

impl Chat {
    pub const fn new() -> Self {
        Self {
            lines: [Line::EMPTY; LOG_CAP],
            count: 0,
            scroll: 0,
            online_users: [Text::empty(); ONLINE_CAP],
            online_count: 1,
            rx: [0; RX_CAP],
            rx_len: 0,
        }
    }

    pub fn push_line(&mut self, user: &str, text: &str, kind: LineKind) {
        if self.count == LOG_CAP {
            self.lines.copy_within(1.., 0);
            self.count -= 1;
        }
        self.lines[self.count] = Line {
            user: Text::from(user),
            text: Text::from(text),
            kind,
        };
        self.count += 1;
        self.scroll = 0;
    }

    pub fn push_sys(&mut self, text: &str) {
        self.push_line("", text, LineKind::System);
    }

    pub fn push_msg(&mut self, user: &str, body: &str, kind: LineKind) {
        let max_first = 48usize.saturating_sub(user.chars().count() + 2).max(18);
        if body.chars().count() <= max_first {
            self.push_line(user, body, kind);
            return;
        }
        let prefix = clip_utf8(body, max_first);
        let split = prefix
            .rfind(' ')
            .filter(|&p| p > 10)
            .unwrap_or(prefix.len());
        self.push_line(user, &body[..split], kind);
        let rest = body[split..].trim_start();
        if !rest.is_empty() {
            self.push_line("", rest, LineKind::Continuation);
        }
    }
}

pub struct App {
    pub mac: [u8; 6],
    pub my_ip: [u8; 4],
    pub net_started: bool,
    pub net_ready: bool,
    pub vault_probed: bool,
    pub show_pw: bool,
    pub muted: bool,
    pub invisible: bool,
    pub settings_open: bool,
    pub settings_cursor: usize,
    pub scroll_accum: f32,

    pub name: Text<15>,
    pub password: Text<32>,
    pub room: Text<15>,
    pub room_secret: Text<32>,
    pub ip: Text<15>,
    pub port: Text<5>,

    pub room_key: [u8; 32],
    pub rng: TlsRng,

    pub cursor: usize,
    pub osk: Osk,
    pub screen: Screen,
    pub status: Text<64>,
    pub chat: Chat,
    pub sock: Option<TcpSocket>,
    pub auth_wait_ticks: u32,
    pub tick: u32,
}

impl App {
    pub fn new(net_started: bool) -> Self {
        let room = Text::from(DEFAULT_ROOM);
        let secret = Text::from(DEFAULT_ROOM_KEY);
        let mac = [0u8; 6];
        let room_key = derive_room_key(room.as_str(), secret.as_str(), &mac, false);
        Self {
            mac,
            my_ip: [0; 4],
            net_started,
            net_ready: false,
            vault_probed: false,
            show_pw: false,
            muted: false,
            invisible: false,
            settings_open: false,
            settings_cursor: 0,
            scroll_accum: 0.0,
            name: Text::from("PS2Player"),
            password: Text::from("ps2pass"),
            room,
            room_secret: secret,
            ip: Text::from("192.168.3.250"),
            port: Text::from("7777"),
            room_key,
            rng: TlsRng::from_hardware_entropy(),
            cursor: 0,
            osk: Osk::new(),
            screen: Screen::Setup,
            status: Text::from("Edite os campos e aperte [Start]."),
            chat: Chat::new(),
            sock: None,
            auth_wait_ticks: 0,
            tick: 0,
        }
    }

    pub fn refresh_room_key(&mut self) {
        self.room_key = derive_room_key(
            self.room.as_str(),
            self.room_secret.as_str(),
            &self.mac,
            false,
        );
    }

    pub fn set_status(&mut self, msg: &str) {
        self.status = Text::from(msg);
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        Synth::set_muted(self.muted);
    }

    pub fn toggle_invisible(&mut self) {
        let next = !self.invisible;
        let flag: &[u8] = if next { b"1" } else { b"0" };
        let ok = self
            .sock
            .as_mut()
            .map(|s| send_parts(s, &[b"INVIS\t", flag, b"\n"]))
            .unwrap_or(false);
        if ok {
            self.invisible = next;
        } else {
            self.disconnect("Conexao perdida.");
        }
    }

    pub fn disconnect(&mut self, msg: &str) {
        self.sock = None;
        self.settings_open = false;
        self.invisible = false;
        self.scroll_accum = 0.0;
        self.screen = Screen::Setup;
        self.set_status(msg);
    }

    pub fn save_mc(&mut self, silent: bool) {
        if !self.net_ready {
            if !silent {
                self.set_status("Aguarde DHCP (MAC) para salvar no MC.");
            }
            return;
        }
        let prof = Profile {
            name: self.name,
            room: self.room,
            room_key: self.room_secret,
            ip: self.ip,
            port: self.port,
            mac_locked: false,
        };
        let ok = save_profile(&self.mac, &mut self.rng, &prof).is_some();
        if !silent {
            if ok {
                Synth::play(SynthPreset::Confirm);
                self.set_status("Perfil cifrado (MAC) salvo no Memory Card.");
            } else {
                Synth::play(SynthPreset::Hit);
                self.set_status("Falha ao gravar no Memory Card.");
            }
        }
    }

    pub fn try_autoload_mc(&mut self) {
        if self.vault_probed || !self.net_ready {
            return;
        }
        self.vault_probed = true;
        if let Some((prof, _)) = load_profile(&self.mac) {
            if prof.name.len > 0 {
                self.name = prof.name;
            }
            if prof.room.len > 0 {
                self.room = prof.room;
            }
            if prof.room_key.len > 0 {
                self.room_secret = prof.room_key;
            }
            if prof.ip.len > 0 {
                self.ip = prof.ip;
            }
            if prof.port.len > 0 {
                self.port = prof.port;
            }
            self.refresh_room_key();
            self.set_status("Perfil carregado do MC! Aperte [Start].");
        }
    }

    pub fn send_encrypted_msg(&mut self, plain: &str) {
        let mut ct = [0u8; 128];
        let Some((nonce, tag, ct_len)) = seal_chat_msg(
            &self.room_key,
            &mut self.rng,
            self.room.as_str(),
            self.name.as_str(),
            &self.mac,
            plain.as_bytes(),
            &mut ct,
        ) else {
            return;
        };
        let mut n_hex = [0u8; 24];
        let mut t_hex = [0u8; 32];
        let mut c_hex = [0u8; 256];
        hex_encode(&nonce, &mut n_hex);
        hex_encode(&tag, &mut t_hex);
        let c_len = hex_encode(&ct[..ct_len], &mut c_hex);

        let sent = self
            .sock
            .as_mut()
            .map(|s| send_parts(s, &[b"MSG\t", &n_hex, b"\t", &t_hex, b"\t", &c_hex[..c_len], b"\n"]))
            .unwrap_or(false);
        if !sent {
            self.disconnect("Conexao perdida ao enviar.");
        }
    }

    pub fn handle_user_command(&mut self, input: &str) {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(rest) = trimmed.strip_prefix("/sala ") {
            let clean = rest.trim();
            if !clean.is_empty() {
                let mut norm = Text::<15>::empty();
                if !clean.starts_with('#') {
                    norm.push(b'#');
                }
                for &b in clean.as_bytes() {
                    norm.push(b);
                }
                self.room = norm;
                self.refresh_room_key();
                let ok = self
                    .sock
                    .as_mut()
                    .map(|s| send_parts(s, &[b"JOIN\t", self.room.as_str().as_bytes(), b"\n"]))
                    .unwrap_or(false);
                if !ok {
                    self.disconnect("Conexao perdida ao trocar sala.");
                }
            }
            return;
        }
        if let Some(rest) = trimmed.strip_prefix("/chave ") {
            let clean = rest.trim();
            if !clean.is_empty() {
                self.room_secret = Text::from(clean);
                self.refresh_room_key();
                self.chat.push_sys("Chave E2EE atualizada.");
            }
            return;
        }
        if trimmed.starts_with('/') {
            let ok = self
                .sock
                .as_mut()
                .map(|s| send_parts(s, &[b"CMD\t", trimmed.as_bytes(), b"\n"]))
                .unwrap_or(false);
            if !ok {
                self.disconnect("Conexao perdida ao enviar comando.");
            }
            return;
        }
        self.send_encrypted_msg(trimmed);
    }

    fn process_line(&mut self, line: &str) {
        let mut it = line.split('\t');
        let cmd = it.next().unwrap_or("");
        match cmd {
            "CHALLENGE" if self.screen == Screen::AuthWait => {
                let Some(nonce_hex) = it.next() else {
                    self.disconnect("Desafio invalido.");
                    return;
                };
                let mut nonce = [0u8; 32];
                let Some(nlen) = hex_decode(nonce_hex.trim().as_bytes(), &mut nonce) else {
                    self.disconnect("Nonce invalido.");
                    return;
                };
                let seed = derive_auth_seed(self.name.as_str(), self.password.as_str(), &self.mac);
                let Some((pk, sig)) =
                    sign_login_challenge(&seed, self.name.as_str(), &self.mac, &nonce[..nlen])
                else {
                    self.disconnect("Falha ao assinar login.");
                    return;
                };
                let mut pk_hex = [0u8; 64];
                let mut sig_hex = [0u8; 128];
                hex_encode(&pk, &mut pk_hex);
                hex_encode(&sig, &mut sig_hex);
                let sent = self
                    .sock
                    .as_mut()
                    .map(|s| send_parts(s, &[b"AUTH\t", &pk_hex, b"\t", &sig_hex, b"\n"]))
                    .unwrap_or(false);
                if !sent {
                    self.disconnect("Falha ao autenticar.");
                }
            }
            "OK" if self.screen == Screen::AuthWait => {
                let info = it.next().unwrap_or("Conectado!");
                self.screen = Screen::Chat;
                self.save_mc(true);
                self.chat.push_sys(info);
                Synth::play(SynthPreset::Confirm);
            }
            "BYE" => {
                let msg = it.next().unwrap_or("Voce saiu do chat.");
                Synth::play(SynthPreset::Click);
                self.disconnect(msg);
            }
            "INVIS" if self.screen == Screen::Chat => {
                self.invisible = it.next().unwrap_or("0").trim() == "1";
            }
            "CLEAR" if self.screen == Screen::Chat => {
                self.chat.count = 0;
                self.chat.scroll = 0;
            }
            "ERR" => {
                let reason = it.next().unwrap_or("Erro do servidor.");
                Synth::play(SynthPreset::Hit);
                self.disconnect(reason);
            }
            "S" if self.screen == Screen::Chat => {
                if let Some(info) = it.next() {
                    self.chat.push_sys(info);
                }
            }
            "ONLINE" if self.screen == Screen::Chat => {
                let list = it.next().unwrap_or("");
                let mut n = 0usize;
                for name in list.split(',').filter(|s| !s.is_empty()) {
                    if n >= ONLINE_CAP {
                        break;
                    }
                    self.chat.online_users[n] = Text::from(name.trim());
                    n += 1;
                }
                self.chat.online_count = n;
            }
            "M" if self.screen == Screen::Chat => {
                let (Some(user), Some(mac_s), Some(n_s), Some(t_s), Some(ct_s)) =
                    (it.next(), it.next(), it.next(), it.next(), it.next())
                else {
                    return;
                };
                let mb = mac_s.trim().as_bytes();
                let mut mac_lower = [0u8; 12];
                for (d, &s) in mac_lower.iter_mut().zip(mb.iter()) {
                    *d = s.to_ascii_lowercase();
                }
                let mut nonce = [0u8; 12];
                let mut tag = [0u8; 16];
                let mut buf = [0u8; 128];
                let ok = mb.len() == 12
                    && hex_decode(n_s.trim().as_bytes(), &mut nonce) == Some(12)
                    && hex_decode(t_s.trim().as_bytes(), &mut tag) == Some(16)
                    && hex_decode(ct_s.trim().as_bytes(), &mut buf)
                        .filter(|&clen| {
                            open_chat_msg(
                                &self.room_key,
                                self.room.as_str(),
                                user,
                                &mac_lower,
                                &nonce,
                                &tag,
                                &mut buf[..clen],
                            )
                        })
                        .map(|clen| {
                            let body = core::str::from_utf8(&buf[..clen]).unwrap_or("");
                            let mine = user == self.name.as_str();
                            self.chat.push_msg(
                                user,
                                body,
                                if mine { LineKind::Mine } else { LineKind::Other },
                            );
                            if !mine {
                                Synth::play(SynthPreset::Coin);
                            }
                        })
                        .is_some();
                if !ok {
                    self.chat
                        .push_msg(user, "[chave E2EE diferente]", LineKind::BadKey);
                }
            }
            _ => {}
        }
    }

    pub fn drain_socket(&mut self) {
        let mut lost = false;
        if let Some(s) = self.sock.as_mut() {
            let room = RX_CAP - self.chat.rx_len;
            if room > 0 {
                let mut tmp = [0u8; 256];
                let want = room.min(tmp.len());
                match s.recv_timeout(&mut tmp[..want], 0) {
                    Ok(0) => lost = true,
                    Ok(n) => {
                        let at = self.chat.rx_len;
                        self.chat.rx[at..at + n].copy_from_slice(&tmp[..n]);
                        self.chat.rx_len += n;
                    }
                    Err(NetError::Timeout) => {}
                    Err(_) => lost = true,
                }
            }
        }

        while let Some(pos) = self.chat.rx[..self.chat.rx_len].iter().position(|&b| b == b'\n') {
            let mut line_copy = [0u8; RX_CAP];
            let mut n = 0usize;
            for &b in &self.chat.rx[..pos] {
                if b != b'\r' && n < RX_CAP {
                    line_copy[n] = b;
                    n += 1;
                }
            }
            self.chat.rx.copy_within(pos + 1..self.chat.rx_len, 0);
            self.chat.rx_len -= pos + 1;
            let s = core::str::from_utf8(&line_copy[..n]).unwrap_or("");
            self.process_line(s);
        }
        if self.chat.rx_len == RX_CAP {
            self.chat.rx_len = 0;
        }
        if lost && self.sock.is_some() {
            self.disconnect("Servidor encerrou a conexao.");
        }
    }
}

pub fn send_parts(sock: &mut TcpSocket, parts: &[&[u8]]) -> bool {
    let mut out = [0u8; 512];
    let mut n = 0;
    for part in parts {
        if n + part.len() > out.len() {
            return false;
        }
        out[n..n + part.len()].copy_from_slice(part);
        n += part.len();
    }
    let mut sent = 0;
    while sent < n {
        match sock.send(&out[sent..n]) {
            Ok(0) | Err(_) => return false,
            Ok(w) => sent += w,
        }
    }
    true
}

pub fn parse_port(s: &str) -> Option<u16> {
    s.trim().parse::<u16>().ok().filter(|p| *p != 0)
}
