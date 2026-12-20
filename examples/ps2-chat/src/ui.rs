//! Clean sprite-enhanced UI with full UTF-8 / lowercase / PT-BR `.ps2font` rendering.

use crate::app::{App, LineKind, Screen, VISIBLE_ROWS};
use crate::crypto::{clip_utf8, format_mac_colon, Text};
use crate::osk::draw_osk;
use crate::sprites::{self, avatar_for_user, ChatAtlas};
use ps2::prelude::*;

fn draw_masked(s: &str, show: bool, out: &mut Text<32>) {
    if show {
        *out = Text::from(s);
    } else {
        *out = Text::empty();
        for _ in 0..s.chars().count().min(16) {
            out.push_char('*');
        }
    }
}

pub fn draw_app(app: &App, atlas: &ChatAtlas, w: f32, h: f32) {
    Draw::batch(|d| {
        d.rect_gradient(0.0, 0.0, w, h, rgb(8, 14, 30), rgb(14, 24, 46))
            .panel(10.0, 8.0, w - 20.0, 30.0, rgb(14, 24, 48), CYAN);
    });

    atlas.draw(sprites::LOGO, 16.0, 11.0, 24.0, 24.0);
    if app.screen == Screen::Chat {
        atlas.text(46.0, 16.0, CYAN, "PS2 Chat");
        atlas.draw(sprites::ROOM, 118.0, 15.0, 16.0, 16.0);
        atlas.text(138.0, 16.0, WHITE, app.room.as_str());
        atlas.draw(sprites::USER, 222.0, 15.0, 16.0, 16.0);
        atlas.text_fmt(242.0, 16.0, GREEN, format_args!("{}", app.chat.online_count));
        if app.invisible {
            atlas.text(266.0, 16.0, GRAY, "[Invis]");
        }
    } else {
        atlas.text(46.0, 16.0, CYAN, "PS2 Chat");
        atlas.draw(sprites::LOCK, 120.0, 15.0, 16.0, 16.0);
        atlas.text(140.0, 16.0, GRAY, "Ed25519 + E2EE");
    }

    let sound_icon = if app.muted {
        sprites::SOUND_OFF
    } else {
        sprites::SOUND_ON
    };
    atlas.draw(sound_icon, w - 310.0, 15.0, 16.0, 16.0);

    let mut mac_str = [0u8; 17];
    let mac_fmt = format_mac_colon(&app.mac, &mut mac_str);
    if app.net_ready {
        atlas.draw(sprites::SIGNAL, w - 286.0, 15.0, 16.0, 16.0);
        atlas.text_fmt(
            w - 266.0,
            16.0,
            GREEN,
            format_args!(
                "{} | {}.{}.{}.{}",
                mac_fmt, app.my_ip[0], app.my_ip[1], app.my_ip[2], app.my_ip[3]
            ),
        );
    } else if app.net_started {
        atlas.draw_spinner(app.tick, w - 196.0, 15.0, 16.0);
        atlas.text(w - 174.0, 16.0, YELLOW, "aguardando DHCP...");
    } else {
        atlas.draw(sprites::WARN, w - 196.0, 15.0, 16.0, 16.0);
        atlas.text(w - 174.0, 16.0, RED, "rede indisponivel");
    }

    match app.screen {
        Screen::Setup | Screen::Connecting | Screen::AuthWait => draw_setup(app, atlas, w, h),
        Screen::Chat => draw_chat(app, atlas, w, h),
    }

    if app.settings_open {
        draw_settings(app, atlas, w, h);
    }
    if app.osk.active {
        draw_osk(&app.osk, atlas, w, h);
    }
}

fn draw_setup(app: &App, atlas: &ChatAtlas, w: f32, h: f32) {
    let left_x = 24.0;
    let left_w = 186.0;
    let right_x = left_x + left_w + 14.0;
    let right_w = w - right_x - 24.0;
    let card_y = 54.0;
    let card_h = 286.0;

    Draw::batch(|d| {
        d.panel(left_x, card_y, left_w, card_h, rgb(12, 20, 40), rgb(56, 98, 158))
            .panel(right_x, card_y, right_w, card_h, rgb(12, 20, 40), rgb(72, 130, 204))
            .panel(10.0, h - 42.0, w - 20.0, 30.0, rgb(14, 24, 48), CYAN);
    });

    atlas.draw(sprites::EMBLEM, left_x + (left_w - 72.0) * 0.5, card_y + 20.0, 72.0, 72.0);
    atlas.text(left_x + 34.0, card_y + 102.0, CYAN, "RustedPS2 Chat");
    atlas.text(left_x + 22.0, card_y + 120.0, GRAY, "Mensageiro TCP + Web");

    atlas.draw(sprites::LOCK, left_x + 16.0, card_y + 154.0, 16.0, 16.0);
    atlas.text(left_x + 38.0, card_y + 155.0, WHITE, "ChaCha20 E2EE");

    atlas.draw(sprites::MC, left_x + 16.0, card_y + 184.0, 16.0, 16.0);
    atlas.text(left_x + 38.0, card_y + 185.0, WHITE, "Cofre MAC no MC");

    atlas.draw(sprites::GLOBE, left_x + 16.0, card_y + 214.0, 16.0, 16.0);
    atlas.text(left_x + 38.0, card_y + 215.0, GRAY, "Painel Web :8080");

    let my_av = avatar_for_user(app.name.as_str());
    atlas.draw(my_av, left_x + 16.0, card_y + 244.0, 24.0, 24.0);
    atlas.text(left_x + 48.0, card_y + 249.0, YELLOW, clip_utf8(app.name.as_str(), 14));

    atlas.text(right_x + 18.0, card_y + 14.0, WHITE, "Conexao & Perfil");
    let mut pw_masked = Text::<32>::empty();
    draw_masked(app.password.as_str(), app.show_pw, &mut pw_masked);

    let rows: [(sprites::Region, &str, &str); 4] = [
        (sprites::USER, "Nome", app.name.as_str()),
        (sprites::KEY, "Senha", pw_masked.as_str()),
        (sprites::GLOBE, "IP", app.ip.as_str()),
        (sprites::PORT, "Porta", app.port.as_str()),
    ];
    for (i, &(icon, label, value)) in rows.iter().enumerate() {
        let y = card_y + 52.0 + i as f32 * 38.0;
        let sel = i == app.cursor;
        if sel {
            draw_panel(right_x + 14.0, y - 6.0, right_w - 28.0, 28.0, rgb(24, 46, 86), CYAN);
        } else {
            draw_rect(right_x + 14.0, y - 6.0, right_w - 28.0, 28.0, rgb(16, 26, 50));
        }
        atlas.draw(icon, right_x + 22.0, y, 16.0, 16.0);
        atlas.text(right_x + 44.0, y + 1.0, GRAY, label);
        atlas.text(
            right_x + 106.0,
            y + 1.0,
            if sel { YELLOW } else { WHITE },
            clip_utf8(value, 22),
        );
        if i == 1 {
            let eye_tint = if app.show_pw {
                Color::NEUTRAL_TINT
            } else {
                tint_rgb(130, 140, 160)
            };
            atlas.draw_tinted(sprites::EYE, right_x + right_w - 40.0, y, 16.0, 16.0, eye_tint);
        }
    }

    let sy = card_y + 216.0;
    let busy = matches!(app.screen, Screen::Connecting | Screen::AuthWait);
    if busy {
        atlas.draw_spinner(app.tick, right_x + 18.0, sy - 2.0, 16.0);
        atlas.text(right_x + 40.0, sy - 1.0, YELLOW, clip_utf8(app.status.as_str(), 40));
    } else {
        atlas.text(right_x + 18.0, sy - 1.0, ORANGE, clip_utf8(app.status.as_str(), 44));
    }
    atlas.text_fmt(
        right_x + 18.0,
        card_y + 250.0,
        GRAY,
        format_args!("Web: http://{}:8080", app.ip.as_str()),
    );

    let fy = h - 32.0;
    atlas.draw(sprites::BTN_DPAD, 18.0, fy - 1.0, 14.0, 14.0);
    atlas.text(36.0, fy - 1.0, GRAY, "Campo");
    atlas.draw(sprites::BTN_CROSS, 98.0, fy - 1.0, 14.0, 14.0);
    atlas.text(116.0, fy - 1.0, WHITE, "Editar");
    atlas.text(182.0, fy - 1.0, GRAY, "[L1] Senha");
    atlas.draw(sprites::BTN_SELECT, 286.0, fy - 1.0, 14.0, 14.0);
    atlas.text(304.0, fy - 1.0, CYAN, "Salvar MC");
    atlas.draw(sprites::BTN_START, 404.0, fy - 1.0, 14.0, 14.0);
    atlas.text(422.0, fy - 1.0, GREEN, "Conectar");
}

fn draw_chat(app: &App, atlas: &ChatAtlas, w: f32, h: f32) {
    let body_y = 44.0;
    let osk_open = app.osk.active;
    let body_h = if osk_open { h - 244.0 } else { h - 94.0 };
    let vis_rows = if osk_open { 8 } else { VISIBLE_ROWS };
    let side_w = 142.0;
    let msg_w = w - 28.0 - side_w;
    let side_x = 18.0 + msg_w;

    Draw::batch(|d| {
        d.panel(10.0, body_y, msg_w, body_h, rgb(11, 18, 36), rgb(64, 108, 168))
            .panel(side_x, body_y, side_w, body_h, rgb(12, 20, 40), rgb(52, 92, 148));
        if !osk_open {
            d.panel(10.0, h - 42.0, w - 20.0, 30.0, rgb(14, 24, 48), CYAN);
        }
    });

    let end = app.chat.count.saturating_sub(app.chat.scroll);
    let start = end.saturating_sub(vis_rows);
    let row_h = 22.0;
    for (row_idx, i) in (start..end).enumerate() {
        let l = &app.chat.lines[i];
        let y = body_y + 8.0 + row_idx as f32 * row_h;
        match l.kind {
            LineKind::System => {
                atlas.text_fmt(
                    20.0,
                    y + 3.0,
                    GRAY,
                    format_args!("* {}", clip_utf8(l.text.as_str(), 54)),
                );
            }
            LineKind::Continuation => {
                atlas.text(44.0, y + 3.0, WHITE, clip_utf8(l.text.as_str(), 51));
            }
            LineKind::Mine | LineKind::Other | LineKind::BadKey => {
                let row_bg = match l.kind {
                    LineKind::Mine => rgb(16, 36, 52),
                    LineKind::Other => rgb(16, 26, 48),
                    _ => rgb(44, 26, 22),
                };
                draw_rect(16.0, y, msg_w - 22.0, row_h - 2.0, row_bg);
                if l.kind == LineKind::BadKey {
                    atlas.draw(sprites::WARN, 20.0, y + 2.0, 16.0, 16.0);
                } else {
                    atlas.draw(avatar_for_user(l.user.as_str()), 20.0, y + 2.0, 16.0, 16.0);
                }
                let ncol = match l.kind {
                    LineKind::Mine => GREEN,
                    LineKind::Other => CYAN,
                    _ => ORANGE,
                };
                atlas.text_fmt(40.0, y + 3.0, ncol, format_args!("{}:", l.user.as_str()));
                let x_off = 40.0 + atlas.text_width(l.user.as_str()) + 12.0;
                let tcol = if l.kind == LineKind::BadKey { ORANGE } else { WHITE };
                atlas.text(x_off, y + 3.0, tcol, l.text.as_str());
            }
        }
    }

    if app.chat.count > vis_rows {
        let track_x = 10.0 + msg_w - 8.0;
        let track_y = body_y + 8.0;
        let track_h = body_h - 16.0;
        let max_scroll = (app.chat.count - vis_rows) as f32;
        let thumb_h = ((vis_rows as f32 / app.chat.count as f32) * track_h).max(20.0);
        let ratio = 1.0 - (app.chat.scroll as f32 / max_scroll);
        let thumb_y = track_y + ratio * (track_h - thumb_h);
        draw_rect(track_x, track_y, 4.0, track_h, rgb(22, 34, 60));
        draw_rect(track_x, thumb_y, 4.0, thumb_h, CYAN);
    }

    atlas.draw(sprites::USER, side_x + 10.0, body_y + 8.0, 16.0, 16.0);
    atlas.text_fmt(
        side_x + 30.0,
        body_y + 9.0,
        CYAN,
        format_args!("Online ({})", app.chat.online_count),
    );
    draw_rect(side_x + 8.0, body_y + 28.0, side_w - 16.0, 1.0, rgb(42, 72, 118));

    let max_online = if osk_open { 6 } else { 11 };
    let visible_online = app.chat.online_count.min(max_online);
    for idx in 0..visible_online {
        let uname = app.chat.online_users[idx].as_str();
        let uy = body_y + 36.0 + idx as f32 * 24.0;
        let is_me = uname == app.name.as_str();
        atlas.draw(avatar_for_user(uname), side_x + 10.0, uy, 18.0, 18.0);
        atlas.text(
            side_x + 34.0,
            uy + 2.0,
            if is_me { GREEN } else { WHITE },
            clip_utf8(uname, 12),
        );
    }

    if !osk_open {
        let fy = h - 32.0;
        atlas.draw(sprites::BTN_CROSS, 18.0, fy - 1.0, 14.0, 14.0);
        atlas.text(36.0, fy - 1.0, YELLOW, "Escrever");
        atlas.text(120.0, fy - 1.0, WHITE, "[Analogico] Rolar");
        atlas.draw(sprites::BTN_SELECT, 278.0, fy - 1.0, 14.0, 14.0);
        atlas.text(296.0, fy - 1.0, CYAN, "Config");
        atlas.text(366.0, fy - 1.0, GRAY, "Digite /exit p/ sair");
    }
}

fn draw_settings(app: &App, atlas: &ChatAtlas, w: f32, h: f32) {
    let (mw, mh) = (340.0, 174.0);
    let (mx, my) = ((w - mw) * 0.5, (h - mh) * 0.5);

    Draw::batch(|d| {
        d.rect(0.0, 0.0, w, h, rgba(4, 8, 18, 0x52))
            .rect(mx + 4.0, my + 4.0, mw, mh, rgba(0, 0, 0, 0x58))
            .panel(mx, my, mw, mh, rgb(12, 20, 40), CYAN);
    });

    atlas.text(mx + 16.0, my + 12.0, CYAN, "Configuracoes");

    let items: [(&str, &str, Rgba32); 3] = [
        (
            "Som SPU2",
            if app.muted { "Mutado" } else { "Ligado" },
            if app.muted { ORANGE } else { GREEN },
        ),
        (
            "Ficar Invisivel",
            if app.invisible { "Sim" } else { "Nao" },
            if app.invisible { YELLOW } else { GRAY },
        ),
        ("Voltar ao Chat", "", WHITE),
    ];

    for (i, &(label, val, vcol)) in items.iter().enumerate() {
        let y = my + 42.0 + i as f32 * 30.0;
        let sel = i == app.settings_cursor;
        if sel {
            draw_panel(mx + 14.0, y - 4.0, mw - 28.0, 24.0, rgb(24, 48, 90), CYAN);
        } else {
            draw_rect(mx + 14.0, y - 4.0, mw - 28.0, 24.0, rgb(16, 26, 50));
        }
        atlas.text(mx + 24.0, y + 1.0, if sel { YELLOW } else { WHITE }, label);
        if !val.is_empty() {
            atlas.text(mx + mw - 88.0, y + 1.0, vcol, val);
        }
    }

    atlas.text(mx + 16.0, my + mh - 38.0, GRAY, "Sair do chat: digite /exit ou /help");
    atlas.draw(sprites::BTN_CROSS, mx + 16.0, my + mh - 20.0, 14.0, 14.0);
    atlas.text(mx + 34.0, my + mh - 20.0, WHITE, "Alterar");
    atlas.draw(sprites::BTN_CIRCLE, mx + 114.0, my + mh - 20.0, 14.0, 14.0);
    atlas.text(mx + 132.0, my + mh - 20.0, GRAY, "Fechar");
}
