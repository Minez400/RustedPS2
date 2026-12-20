//! Compact 4x13 multi-page PS2 keyboard layouts (`ABC` / `abc` / `!@#`) for the Text Editor.

pub const KBD_ROWS: usize = 4;
pub const KBD_COLS: usize = 13;

pub const KEY_DEL: u8 = 0x08;
pub const KEY_ENTER: u8 = 0x0D;
pub const KEY_SPACE: u8 = b' ';

const KEYS_UPPER: [[u8; KBD_COLS]; KBD_ROWS] = [
    *b"1234567890-_.",
    *b"ABCDEFGHIJKLM",
    *b"NOPQRSTUVWXYZ",
    *b"/=:+,;!?() \x08\x0D",
];

const KEYS_LOWER: [[u8; KBD_COLS]; KBD_ROWS] = [
    *b"1234567890-_.",
    *b"abcdefghijklm",
    *b"nopqrstuvwxyz",
    *b"/=:+,;!?() \x08\x0D",
];

const KEYS_SYMBOLS: [[u8; KBD_COLS]; KBD_ROWS] = [
    *b"!@#$%^&*()_+-",
    *b"=[]{}<>\\|/;:'",
    *b"\"`,.~?0123456",
    *b"789+-*/=%& \x08\x0D",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeyboardPage {
    Upper,
    Lower,
    Symbols,
}

impl KeyboardPage {
    pub const fn next(self) -> Self {
        match self {
            Self::Upper => Self::Lower,
            Self::Lower => Self::Symbols,
            Self::Symbols => Self::Upper,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Upper => "ABC",
            Self::Lower => "abc",
            Self::Symbols => "!@#",
        }
    }

    pub const fn key_at(self, row: usize, col: usize) -> u8 {
        match self {
            Self::Upper => KEYS_UPPER[row][col],
            Self::Lower => KEYS_LOWER[row][col],
            Self::Symbols => KEYS_SYMBOLS[row][col],
        }
    }
}
