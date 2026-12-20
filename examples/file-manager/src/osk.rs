//! On-screen virtual keyboard (OSK) for folder/file names, renaming, and external PS2 paths.

use ps2::api::PadHandle;
use ps2::prelude::Btn;

pub const OSK_ROWS: usize = 4;
pub const OSK_COLS: usize = 12;

const LOWER_KEYS: [[u8; OSK_COLS]; OSK_ROWS] = [
    *b"1234567890_:",
    *b"abcdefghijkl",
    *b"mnopqrstuvwx",
    *b"yz.-/\\; \x08\x0D\x1B ",
];

const UPPER_KEYS: [[u8; OSK_COLS]; OSK_ROWS] = [
    *b"1234567890_:",
    *b"ABCDEFGHIJKL",
    *b"MNOPQRSTUVWX",
    *b"YZ.-/\\; \x08\x0D\x1B ",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OskPurpose {
    NewFolder,
    NewFile,
    Rename,
    ExternalPath,
}

pub enum OskOutcome {
    None,
    Confirmed(OskPurpose),
    Cancelled,
}

pub struct OskState {
    pub active: bool,
    pub purpose: OskPurpose,
    pub buf: [u8; 96],
    pub len: usize,
    pub row: usize,
    pub col: usize,
    pub uppercase: bool,
}

impl OskState {
    pub const fn new() -> Self {
        Self {
            active: false,
            purpose: OskPurpose::NewFolder,
            buf: [0; 96],
            len: 0,
            row: 1,
            col: 0,
            uppercase: true,
        }
    }

    pub fn open(&mut self, purpose: OskPurpose, seed: &str) {
        self.active = true;
        self.purpose = purpose;
        self.buf = [0; 96];
        let b = seed.as_bytes();
        let n = b.len().min(95);
        self.buf[..n].copy_from_slice(&b[..n]);
        self.len = n;
        self.row = 1;
        self.col = 0;
        self.uppercase = !matches!(purpose, OskPurpose::ExternalPath);
    }

    pub fn text(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    pub fn key_at(&self, r: usize, c: usize) -> u8 {
        if self.uppercase {
            UPPER_KEYS[r][c]
        } else {
            LOWER_KEYS[r][c]
        }
    }

    pub fn handle_input(&mut self, p0: PadHandle) -> OskOutcome {
        if p0.just_pressed(Btn::Up) {
            self.row = (self.row + OSK_ROWS - 1) % OSK_ROWS;
        } else if p0.just_pressed(Btn::Down) {
            self.row = (self.row + 1) % OSK_ROWS;
        }
        if p0.just_pressed(Btn::Left) {
            self.col = (self.col + OSK_COLS - 1) % OSK_COLS;
        } else if p0.just_pressed(Btn::Right) {
            self.col = (self.col + 1) % OSK_COLS;
        }

        if p0.just_pressed(Btn::L2) || p0.just_pressed(Btn::R2) {
            self.uppercase = !self.uppercase;
        } else if p0.just_pressed(Btn::Square) {
            self.pop_char();
        } else if p0.just_pressed(Btn::Triangle) {
            let extra = if matches!(self.purpose, OskPurpose::ExternalPath) {
                b'/'
            } else {
                b'_'
            };
            self.push_char(extra);
        } else if p0.just_pressed(Btn::Start) {
            if self.len > 0 {
                self.active = false;
                return OskOutcome::Confirmed(self.purpose);
            }
        } else if p0.just_pressed(Btn::Circle) {
            self.active = false;
            return OskOutcome::Cancelled;
        } else if p0.just_pressed(Btn::Cross) {
            match self.key_at(self.row, self.col) {
                b'\x08' => self.pop_char(),
                b'\x0D' => {
                    if self.len > 0 {
                        self.active = false;
                        return OskOutcome::Confirmed(self.purpose);
                    }
                }
                b'\x1B' => {
                    self.active = false;
                    return OskOutcome::Cancelled;
                }
                b' ' => {
                    let ch = if matches!(self.purpose, OskPurpose::ExternalPath) {
                        b' '
                    } else {
                        b'_'
                    };
                    self.push_char(ch);
                }
                ch => self.push_char(ch),
            }
        }

        OskOutcome::None
    }

    fn push_char(&mut self, ch: u8) {
        let cap = if matches!(self.purpose, OskPurpose::ExternalPath) {
            95
        } else {
            47
        };
        if self.len < cap && is_valid_char(ch, self.purpose) {
            self.buf[self.len] = ch;
            self.len += 1;
        }
    }

    fn pop_char(&mut self) {
        if self.len == 0 {
            return;
        }
        self.len -= 1;
        while self.len > 0 && (self.buf[self.len] & 0xC0) == 0x80 {
            self.buf[self.len] = 0;
            self.len -= 1;
        }
        self.buf[self.len] = 0;
    }
}

fn is_valid_char(ch: u8, purpose: OskPurpose) -> bool {
    if ch.is_ascii_alphanumeric() || matches!(ch, b'_' | b'-' | b'.') {
        return true;
    }
    matches!(purpose, OskPurpose::ExternalPath)
        && matches!(ch, b':' | b'/' | b'\\' | b';' | b' ')
}
