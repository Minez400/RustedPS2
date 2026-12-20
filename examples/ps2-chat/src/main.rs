#![no_std]
#![no_main]
#![forbid(unsafe_code)]

//! Chat TCP + Web para PlayStation 2:
//! - Tela inicial simples (`Nome`, `Senha`, `IP`, `Porta`) com sprites pixel-art e cofre no MC
//! - Autenticacao Ed25519 + mensagens E2EE ChaCha20-Poly1305 com avatares e lista online
//! - Scroll suave no analogico, teclado virtual completo (`abc`/`ABC`/`SYM`) e menu `Select`
//! - Comandos configuraveis no servidor Python (`server/commands.json`, ex.: `/exit`, `/help`, `/dado`)

mod app;
mod crypto;
mod osk;
mod sprites;
mod ui;
mod vault;

use app::{parse_port, send_parts, App, Chat, Screen, VISIBLE_ROWS};
use crypto::{hex_encode, Text};
use osk::{Field, OskResult};
use ps2::net::{Ipv4Addr, SocketAddrV4, TcpSocket};
use ps2::prelude::*;
use sprites::ChatAtlas;

fn poll_dhcp(app: &mut App) {
    if app.net_started && !app.net_ready && app.tick % 20 == 0 {
        if let Some(cfg) = ps2::net::ip_config() {
            if cfg.is_ready() {
                app.net_ready = true;
                app.my_ip = cfg.ip;
                app.mac.copy_from_slice(&cfg.hw_addr[..6]);
                app.rng.mix_entropy(&app.mac);
                app.rng.mix_entropy(&app.my_ip);
                app.refresh_room_key();
                app.try_autoload_mc();
            }
        }
    }
}

fn update_setup(app: &mut App, p: PadHandle) {
    if p.nav_just_pressed(Btn::Up) {
        app.cursor = (app.cursor + 3) % 4;
        Synth::play(SynthPreset::Click);
    }
    if p.nav_just_pressed(Btn::Down) {
        app.cursor = (app.cursor + 1) % 4;
        Synth::play(SynthPreset::Click);
    }
    if p.just_pressed(Btn::L1) {
        app.show_pw = !app.show_pw;
        Synth::play(SynthPreset::Click);
    }
    if p.just_pressed(Btn::Select) {
        app.save_mc(false);
    }
    if p.just_pressed(Btn::Cross) {
        Synth::play(SynthPreset::Click);
        match app.cursor {
            0 => app.osk.open(Field::Name, app.name.as_str(), 15),
            1 => app.osk.open(Field::Password, app.password.as_str(), 32),
            2 => app.osk.open(Field::Ip, app.ip.as_str(), 15),
            _ => app.osk.open(Field::Port, app.port.as_str(), 5),
        }
    }
    if p.just_pressed(Btn::Start) {
        if !app.net_ready {
            app.set_status("Aguardando IP via DHCP...");
        } else if app.name.len == 0 || app.password.len == 0 {
            app.set_status("Informe nome e senha.");
        } else if Ipv4Addr::parse(app.ip.as_str()).is_err() {
            app.set_status("IP invalido (ex: 192.168.3.250).");
        } else if parse_port(app.port.as_str()).is_none() {
            app.set_status("Porta invalida.");
        } else {
            app.refresh_room_key();
            app.screen = Screen::Connecting;
            app.set_status("Conectando...");
            Synth::play(SynthPreset::Confirm);
        }
    }
}

fn update_connecting(app: &mut App) {
    if app.tick % 2 != 0 {
        return;
    }
    let addr = Ipv4Addr::parse(app.ip.as_str()).ok();
    let prt = parse_port(app.port.as_str());
    match (addr, prt) {
        (Some(a), Some(pt)) => match TcpSocket::connect(SocketAddrV4::new(a, pt)) {
            Ok(mut s) => {
                let mut mac_hex = [0u8; 12];
                hex_encode(&app.mac, &mut mac_hex);
                let ok = send_parts(
                    &mut s,
                    &[
                        b"HELLO\t",
                        app.name.as_str().as_bytes(),
                        b"\t",
                        &mac_hex,
                        b"\t",
                        app.room.as_str().as_bytes(),
                        b"\n",
                    ],
                );
                if ok {
                    app.chat = Chat::new();
                    app.sock = Some(s);
                    app.auth_wait_ticks = 0;
                    app.screen = Screen::AuthWait;
                    app.set_status("Autenticando...");
                } else {
                    app.disconnect("Falha ao enviar HELLO.");
                }
            }
            Err(_) => {
                Synth::play(SynthPreset::Hit);
                app.disconnect("Nao conectou. Servidor ligado?");
            }
        },
        _ => app.screen = Screen::Setup,
    }
}

fn update_settings(app: &mut App, p: PadHandle) {
    if p.just_pressed(Btn::Select) || p.just_pressed(Btn::Circle) {
        app.settings_open = false;
        Synth::play(SynthPreset::Click);
        return;
    }
    if p.nav_just_pressed(Btn::Up) {
        app.settings_cursor = (app.settings_cursor + 2) % 3;
        Synth::play(SynthPreset::Click);
    }
    if p.nav_just_pressed(Btn::Down) {
        app.settings_cursor = (app.settings_cursor + 1) % 3;
        Synth::play(SynthPreset::Click);
    }
    let activate = p.just_pressed(Btn::Cross)
        || p.nav_just_pressed(Btn::Left)
        || p.nav_just_pressed(Btn::Right);
    if activate {
        match app.settings_cursor {
            0 => {
                app.toggle_mute();
                if !app.muted {
                    Synth::play(SynthPreset::Click);
                }
            }
            1 => {
                app.toggle_invisible();
                Synth::play(SynthPreset::Click);
            }
            _ => {
                app.settings_open = false;
                Synth::play(SynthPreset::Click);
            }
        }
    }
}

fn update_chat(app: &mut App, p: PadHandle) {
    if p.just_pressed(Btn::Select) {
        app.settings_open = true;
        app.settings_cursor = 0;
        Synth::play(SynthPreset::Click);
        return;
    }
    if p.just_pressed(Btn::Cross) || p.just_pressed(Btn::Triangle) {
        Synth::play(SynthPreset::Click);
        app.osk.open(Field::Message, "", 72);
        return;
    }

    // Smooth scroll using left or right analog stick (+ L1/R1 fallback)
    let max_scroll = app.chat.count.saturating_sub(VISIBLE_ROWS);
    let ly = p.left_stick_deadzone(0.22)[1];
    let ry = p.right_stick_deadzone(0.22)[1];
    let stick_y = if abs(ry) > abs(ly) { ry } else { ly };
    if abs(stick_y) > 0.01 {
        // Pushing stick up (negative Y) scrolls back into older history
        app.scroll_accum += -stick_y * dt() * 14.0;
        while app.scroll_accum >= 1.0 {
            app.chat.scroll = (app.chat.scroll + 1).min(max_scroll);
            app.scroll_accum -= 1.0;
        }
        while app.scroll_accum <= -1.0 {
            app.chat.scroll = app.chat.scroll.saturating_sub(1);
            app.scroll_accum += 1.0;
        }
    } else {
        app.scroll_accum = 0.0;
    }

    if p.just_pressed(Btn::L1) {
        app.chat.scroll = (app.chat.scroll + 3).min(max_scroll);
    }
    if p.just_pressed(Btn::R1) {
        app.chat.scroll = app.chat.scroll.saturating_sub(3);
    }
}

#[ps2::main(audio = true)]
fn main() {
    let atlas = ChatAtlas::load();
    let bundle = ps2::embed_native_net_irx!("irx");
    let net_started = ps2::net::start_with_bundle(&bundle).is_ok();
    let mut app = App::new(net_started);

    while next_frame() {
        let (sw, sh) = screen_size();
        let p = pad(0);
        app.tick = app.tick.wrapping_add(1);

        poll_dhcp(&mut app);

        if app.osk.active {
            if let OskResult::Done = app.osk.update(p) {
                let s = app.osk.text;
                match app.osk.field {
                    Field::Name => app.name = Text::from(s.as_str()),
                    Field::Password => app.password = Text::from(s.as_str()),
                    Field::Ip => app.ip = Text::from(s.as_str()),
                    Field::Port => app.port = Text::from(s.as_str()),
                    Field::Message => app.handle_user_command(s.as_str()),
                }
            }
        } else if app.settings_open {
            update_settings(&mut app, p);
        } else {
            match app.screen {
                Screen::Setup => update_setup(&mut app, p),
                Screen::Connecting => update_connecting(&mut app),
                Screen::AuthWait => {
                    app.auth_wait_ticks += 1;
                    if app.auth_wait_ticks > 300 {
                        Synth::play(SynthPreset::Hit);
                        app.disconnect("Timeout na autenticacao.");
                    }
                }
                Screen::Chat => update_chat(&mut app, p),
            }
        }

        if matches!(app.screen, Screen::AuthWait | Screen::Chat) {
            app.drain_socket();
        }

        ui::draw_app(&app, &atlas, sw as f32, sh as f32);
    }
}
