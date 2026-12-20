//! Virtual on-screen keyboard (OSK) with Lowercase, Uppercase, Symbols & PT-BR Accents layers.

use crate::crypto::Text;
use crate::sprites::{self, ChatAtlas};
use ps2::prelude::*;

const OSK_ROWS: usize = 4;
const OSK_COLS: usize = 12;

const LOWER: [[char; OSK_COLS]; OSK_ROWS] = [
    ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0', '-', '='],
    ['q', 'w', 'e', 'r', 't', 'y', 'u', 'i', 'o', 'p', '[', ']'],
    ['a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l', ';', '\'', '/'],
    ['z', 'x', 'c', 'v', 'b', 'n', 'm', ',', '.', ':', '_', ' '],
];

const UPPER: [[char; OSK_COLS]; OSK_ROWS] = [
    ['!', '@', '#', '$', '%', '^', '&', '*', '(', ')', '_', '+'],
    ['Q', 'W', 'E', 'R', 'T', 'Y', 'U', 'I', 'O', 'P', '{', '}'],
    ['A', 'S', 'D', 'F', 'G', 'H', 'J', 'K', 'L', ':', '"', '|'],
    ['Z', 'X', 'C', 'V', 'B', 'N', 'M', '<', '>', '?', '~', ' '],
];

const SYMBOLS: [[char; OSK_COLS]; OSK_ROWS] = [
    ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0', '/', '\\'],
    ['!', '@', '#', '$', '%', '^', '&', '*', '(', ')', '_', '+'],
    ['-', '=', '[', ']', '{', '}', ';', ':', '\'', '"', '|', '`'],
    ['.', ',', '<', '>', '?', '~', '!', '/', '#', '+', '-', ' '],
];

const ACCENTS: [[char; OSK_COLS]; OSK_ROWS] = [
    ['á', 'à', 'â', 'ã', 'é', 'ê', 'í', 'ó', 'ô', 'õ', 'ú', 'ç'],
    ['Á', 'À', 'Â', 'Ã', 'É', 'Ê', 'Í', 'Ó', 'Ô', 'Õ', 'Ú', 'Ç'],
    ['ü', 'Ü', 'ñ', 'Ñ', '°', 'º', 'ª', '§', '£', '¢', '€', '¥'],
    ['«', '»', '¡', '¿', '!', '?', ':', ';', '"', '\'', '/', ' '],
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Password,
    Ip,
    Port,
    Message,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OskLayer {
    Lower,
    Upper,
    Symbols,
    Accents,
}

pub struct Osk {
    pub active: bool,
    pub field: Field,
    pub text: Text<96>,
    cap: usize,
    row: usize,
    col: usize,
    layer: OskLayer,
}

pub enum OskResult {
    None,
    Done,
    Cancel,
}

impl Osk {
    pub const fn new() -> Self {
        Self {
            active: false,
            field: Field::Name,
            text: Text::empty(),
            cap: 15,
            row: 1,
            col: 0,
            layer: OskLayer::Lower,
        }
    }

    pub fn open(&mut self, field: Field, seed: &str, cap: usize) {
        self.active = true;
        self.field = field;
        self.text = Text::from(seed);
        while self.text.len > cap {
            self.text.pop_char();
        }
        self.cap = cap;
        self.row = 1;
        self.col = 0;
        self.layer = OskLayer::Lower;
    }

    fn grid(&self) -> &'static [[char; OSK_COLS]; OSK_ROWS] {
        match self.layer {
            OskLayer::Lower => &LOWER,
            OskLayer::Upper => &UPPER,
            OskLayer::Symbols => &SYMBOLS,
            OskLayer::Accents => &ACCENTS,
        }
    }

    pub fn update(&mut self, p: PadHandle) -> OskResult {
        let mut moved = false;
        if p.nav_just_pressed(Btn::Up) {
            self.row = (self.row + OSK_ROWS - 1) % OSK_ROWS;
            moved = true;
        }
        if p.nav_just_pressed(Btn::Down) {
            self.row = (self.row + 1) % OSK_ROWS;
            moved = true;
        }
        if p.nav_just_pressed(Btn::Left) {
            self.col = (self.col + OSK_COLS - 1) % OSK_COLS;
            moved = true;
        }
        if p.nav_just_pressed(Btn::Right) {
            self.col = (self.col + 1) % OSK_COLS;
            moved = true;
        }
        if moved {
            Synth::play(SynthPreset::Click);
        }
        if p.just_pressed(Btn::L2) {
            self.layer = match self.layer {
                OskLayer::Upper => OskLayer::Lower,
                _ => OskLayer::Upper,
            };
            Synth::play(SynthPreset::Click);
        }
        if p.just_pressed(Btn::R2) {
            self.layer = match self.layer {
                OskLayer::Symbols => OskLayer::Accents,
                OskLayer::Accents => OskLayer::Lower,
                _ => OskLayer::Symbols,
            };
            Synth::play(SynthPreset::Click);
        }
        if p.just_pressed(Btn::Triangle) && self.text.len < self.cap {
            self.text.push_char(' ');
            Synth::play(SynthPreset::Click);
        }
        if p.just_pressed(Btn::Square) {
            self.text.pop_char();
            Synth::play(SynthPreset::Click);
        }
        if p.just_pressed(Btn::Cross) {
            let k = self.grid()[self.row][self.col];
            if self.text.len + k.len_utf8() <= self.cap {
                self.text.push_char(k);
                Synth::play(SynthPreset::Click);
            }
        }
        if p.just_pressed(Btn::Start) && self.text.len > 0 {
            self.active = false;
            Synth::play(SynthPreset::Confirm);
            return OskResult::Done;
        }
        if p.just_pressed(Btn::Circle) {
            self.active = false;
            return OskResult::Cancel;
        }
        OskResult::None
    }
}

pub fn draw_osk(osk: &Osk, atlas: &ChatAtlas, w: f32, h: f32) {
    let mw = w - 20.0;
    let mh = 186.0;
    let mx = 10.0;
    let my = h - mh - 8.0;

    Draw::batch(|d| {
        if osk.field != Field::Message {
            d.rect(0.0, 0.0, w, h, rgba(4, 8, 18, 0x48));
        }
        d.panel(mx, my, mw, mh, rgb(10, 18, 36), CYAN)
            .panel(
                mx + 12.0,
                my + 26.0,
                mw - 24.0,
                22.0,
                rgb(20, 32, 56),
                rgb(64, 128, 196),
            );
    });

    let title = match osk.field {
        Field::Name => "Seu Nome",
        Field::Password => "Senha (nao sai do PS2)",
        Field::Ip => "IP do Servidor",
        Field::Port => "Porta TCP",
        Field::Message => "Mensagem (/help, /exit, /sala #x)",
    };
    atlas.text(mx + 12.0, my + 7.0, CYAN, title);

    let (badge, bcol) = match osk.layer {
        OskLayer::Lower => ("abc", GRAY),
        OskLayer::Upper => ("ABC", YELLOW),
        OskLayer::Symbols => ("SYM", GREEN),
        OskLayer::Accents => ("ÁÉÇ", CYAN),
    };
    draw_rect(mx + mw - 54.0, my + 6.0, 42.0, 15.0, rgb(24, 44, 78));
    atlas.text(mx + mw - 46.0, my + 7.0, bcol, badge);

    atlas.text_fmt(mx + 18.0, my + 30.0, WHITE, format_args!("{}_", osk.text.as_str()));

    let grid = osk.grid();
    let cell_w = 46.0;
    let cell_h = 22.0;
    let gap_x = 3.0;
    let gap_y = 3.0;
    let grid_w = OSK_COLS as f32 * (cell_w + gap_x) - gap_x;
    let gx0 = mx + (mw - grid_w) * 0.5;
    let gy0 = my + 56.0;

    for (r, row_keys) in grid.iter().enumerate() {
        for (c, &k) in row_keys.iter().enumerate() {
            let x = gx0 + c as f32 * (cell_w + gap_x);
            let y = gy0 + r as f32 * (cell_h + gap_y);
            let sel = r == osk.row && c == osk.col;
            if sel {
                draw_panel(x, y, cell_w, cell_h, YELLOW, WHITE);
            } else {
                draw_rect(x, y, cell_w, cell_h, rgb(18, 28, 52));
            }
            let ch = if k == ' ' { '_' } else { k };
            let mut ch_buf = [0u8; 4];
            let s = ch.encode_utf8(&mut ch_buf);
            let col = if sel { BLACK } else { WHITE };
            atlas.text(x + 19.0, y + 4.0, col, s);
        }
    }

    let fy = my + mh - 20.0;
    atlas.draw(sprites::BTN_CROSS, mx + 12.0, fy - 1.0, 14.0, 14.0);
    atlas.text(mx + 30.0, fy - 1.0, WHITE, "Digitar");
    atlas.draw(sprites::BTN_SQUARE, mx + 96.0, fy - 1.0, 14.0, 14.0);
    atlas.text(mx + 114.0, fy - 1.0, GRAY, "Apagar");
    atlas.draw(sprites::BTN_TRIANGLE, mx + 176.0, fy - 1.0, 14.0, 14.0);
    atlas.text(mx + 194.0, fy - 1.0, GRAY, "Espaco");
    atlas.text(mx + 258.0, fy - 1.0, CYAN, "[L2] Aa  [R2] Sym/ÁÉÇ");
    atlas.draw(sprites::BTN_START, mx + 446.0, fy - 1.0, 14.0, 14.0);
    atlas.text(mx + 464.0, fy - 1.0, GREEN, "OK");
    atlas.draw(sprites::BTN_CIRCLE, mx + 498.0, fy - 1.0, 14.0, 14.0);
    atlas.text(mx + 516.0, fy - 1.0, GRAY, "Voltar");
}
