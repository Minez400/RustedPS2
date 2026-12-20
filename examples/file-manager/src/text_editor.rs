//! Zero-alloc `#![no_std]` PS2 128 KB text editor with UTF-8 cursor tracking, fullscreen mode, and VFS save.

use ps2::api::PadHandle;
use ps2::prelude::Btn;

use crate::encoding::{next_char_boundary, prev_char_boundary, strip_utf8_bom, visible_col_count};
pub use crate::text_kbd::{KeyboardPage, KBD_COLS, KBD_ROWS, KEY_DEL, KEY_ENTER, KEY_SPACE};
use crate::vfs_helpers::{fmt_into, set_status_buf, DeviceKind};
use crate::vfs_rw::VfsWriter;

pub const TEXT_EDIT_CAP: usize = 131_072; // 128 KB in EE .bss

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditorOutcome {
    None,
    Closed { saved: bool },
}

pub struct TextEditorState {
    pub active: bool,
    pub fullscreen: bool,
    pub kbd_open: bool,
    pub confirm_discard: bool,
    pub dirty: bool,
    pub saved_any: bool,
    pub truncated: bool,
    pub read_only: bool,
    pub line_numbers: bool,
    pub is_external: bool,
    pub dev: DeviceKind,
    pub rel_path: [u8; 224],
    pub rel_len: u8,
    pub title: [u8; 48],
    pub title_len: u8,
    pub buf: [u8; TEXT_EDIT_CAP],
    pub len: usize,
    pub cursor: usize,
    pub scroll_line: usize,
    pub scroll_col: usize,
    pub last_vis_rows: usize,
    pub last_vis_cols: usize,
    pub kbd_page: KeyboardPage,
    pub kbd_row: usize,
    pub kbd_col: usize,
    hold_dir: [f32; 4],
    pub msg: [u8; 64],
    pub msg_len: usize,
}

impl TextEditorState {
    pub const fn new() -> Self {
        Self {
            active: false,
            fullscreen: true,
            kbd_open: false,
            confirm_discard: false,
            dirty: false,
            saved_any: false,
            truncated: false,
            read_only: false,
            line_numbers: true,
            is_external: false,
            dev: DeviceKind::Host,
            rel_path: [0; 224],
            rel_len: 0,
            title: [0; 48],
            title_len: 0,
            buf: [0; TEXT_EDIT_CAP],
            len: 0,
            cursor: 0,
            scroll_line: 0,
            scroll_col: 0,
            last_vis_rows: 20,
            last_vis_cols: 92,
            kbd_page: KeyboardPage::Lower,
            kbd_row: 1,
            kbd_col: 0,
            hold_dir: [0.0; 4],
            msg: [0; 64],
            msg_len: 0,
        }
    }

    pub fn title_str(&self) -> &str {
        core::str::from_utf8(&self.title[..self.title_len as usize]).unwrap_or("")
    }

    pub fn msg_str(&self) -> &str {
        core::str::from_utf8(&self.msg[..self.msg_len]).unwrap_or("")
    }

    pub fn set_msg(&mut self, text: &str) {
        let mut tmp = [0u8; 96];
        let mut tmp_len = 0usize;
        set_status_buf(&mut tmp, &mut tmp_len, format_args!("{}", text));
        let n = tmp_len.min(self.msg.len());
        self.msg[..n].copy_from_slice(&tmp[..n]);
        self.msg_len = n;
    }

    pub fn open_new(&mut self, dev: DeviceKind, rel_path: &str, title: &str) {
        self.reset_meta(dev, rel_path, title, false, false);
        self.len = 0;
        self.cursor = 0;
        self.kbd_open = true;
        self.kbd_page = KeyboardPage::Lower;
        self.set_msg("Novo arquivo pronto. Digite com [X] e salve com [Start].");
    }

    pub fn open_loaded_in_place(
        &mut self,
        dev: DeviceKind,
        rel_or_full: &str,
        title: &str,
        raw_len: usize,
        truncated: bool,
        is_external: bool,
    ) {
        self.reset_meta(dev, rel_or_full, title, truncated, is_external);
        let limit = raw_len.min(TEXT_EDIT_CAP);
        let bom_skip = strip_utf8_bom(&self.buf[..limit]).len();
        let start = limit - bom_skip;
        let mut out = 0usize;
        for i in start..limit {
            let b = self.buf[i];
            if b == b'\r' {
                continue;
            }
            self.buf[out] = if b == b'\t' {
                b' '
            } else if b == b'\n' || b >= 0x20 {
                b
            } else {
                b'.'
            };
            out += 1;
        }
        for b in &mut self.buf[out..limit] {
            *b = 0;
        }
        self.len = out;
        self.cursor = 0;
        self.kbd_open = false;
        if self.truncated {
            self.set_msg("Aviso: limite de 128 KB atingido; somente leitura.");
        } else if self.read_only {
            self.set_msg("Modo leitura: dispositivo protegido contra escrita.");
        } else {
            self.set_msg("[D-Pad] Mover  [X] Teclado  [Start] Salvar  [Select] Tela Cheia/Janela");
        }
    }

    fn reset_meta(
        &mut self,
        dev: DeviceKind,
        rel_or_full: &str,
        title: &str,
        truncated: bool,
        is_external: bool,
    ) {
        self.active = true;
        self.fullscreen = true;
        self.confirm_discard = false;
        self.dirty = false;
        self.saved_any = false;
        self.truncated = truncated;
        self.is_external = is_external;
        self.read_only = !dev.can_write() || truncated;
        self.dev = dev;
        let rb = rel_or_full.as_bytes();
        let rn = rb.len().min(self.rel_path.len());
        self.rel_path[..rn].copy_from_slice(&rb[..rn]);
        self.rel_len = rn as u8;
        let tb = title.as_bytes();
        let tn = tb.len().min(self.title.len());
        self.title[..tn].copy_from_slice(&tb[..tn]);
        self.title_len = tn as u8;
        self.scroll_line = 0;
        self.scroll_col = 0;
        self.kbd_row = 1;
        self.kbd_col = 0;
        self.hold_dir = [0.0; 4];
    }

    pub fn key_at(&self, r: usize, c: usize) -> u8 {
        self.kbd_page.key_at(r, c)
    }

    pub fn cursor_line_col(&self) -> (usize, usize) {
        let mut line = 0usize;
        let mut line_start = 0usize;
        let lim = self.cursor.min(self.len);
        for (i, &b) in self.buf[..lim].iter().enumerate() {
            if b == b'\n' {
                line += 1;
                line_start = i + 1;
            }
        }
        let col = visible_col_count(&self.buf[line_start..lim]);
        (line, col)
    }

    pub fn total_lines(&self) -> usize {
        1 + self.buf[..self.len].iter().filter(|&&b| b == b'\n').count()
    }

    pub fn insert_byte(&mut self, b: u8) {
        if self.read_only || self.len >= TEXT_EDIT_CAP {
            if self.len >= TEXT_EDIT_CAP {
                self.set_msg("Buffer cheio (max 128 KB).");
            }
            return;
        }
        let pos = self.cursor.min(self.len);
        self.buf.copy_within(pos..self.len, pos + 1);
        self.buf[pos] = b;
        self.len += 1;
        self.cursor = pos + 1;
        self.dirty = true;
    }

    pub fn backspace(&mut self) {
        if self.read_only || self.cursor == 0 || self.len == 0 {
            return;
        }
        let pos = self.cursor.min(self.len);
        let prev = prev_char_boundary(&self.buf[..self.len], pos);
        let span = pos - prev;
        self.buf.copy_within(pos..self.len, prev);
        self.len -= span;
        for b in &mut self.buf[self.len..self.len + span] {
            *b = 0;
        }
        self.cursor = prev;
        self.dirty = true;
    }

    pub fn move_left(&mut self) {
        self.cursor = prev_char_boundary(&self.buf[..self.len], self.cursor);
    }

    pub fn move_right(&mut self) {
        self.cursor = next_char_boundary(&self.buf[..self.len], self.cursor);
    }

    pub fn move_vertical(&mut self, delta: isize) {
        let (cur_line, target_col) = self.cursor_line_col();
        let wanted = if delta < 0 {
            cur_line.saturating_sub((-delta) as usize)
        } else {
            (cur_line + delta as usize).min(self.total_lines().saturating_sub(1))
        };
        self.cursor = self.offset_for_line_col(wanted, target_col);
    }

    fn offset_for_line_col(&self, target_line: usize, target_col: usize) -> usize {
        let mut line = 0usize;
        let mut line_start = 0usize;
        for (i, &b) in self.buf[..self.len].iter().enumerate() {
            if line == target_line {
                break;
            }
            if b == b'\n' {
                line += 1;
                line_start = i + 1;
            }
        }
        let mut pos = line_start;
        let mut col = 0usize;
        while pos < self.len && self.buf[pos] != b'\n' && col < target_col {
            pos = next_char_boundary(&self.buf[..self.len], pos);
            col += 1;
        }
        pos
    }

    pub fn ensure_visible(&mut self, vis_rows: usize, vis_cols: usize) {
        let (line, col) = self.cursor_line_col();
        if line < self.scroll_line {
            self.scroll_line = line;
        } else if line >= self.scroll_line + vis_rows {
            self.scroll_line = line + 1 - vis_rows;
        }
        if col < self.scroll_col {
            self.scroll_col = col;
        } else if col >= self.scroll_col + vis_cols {
            self.scroll_col = col + 1 - vis_cols;
        }
    }

    pub fn save(&mut self) -> Result<(), &'static str> {
        if self.truncated {
            self.set_msg("Arquivo >128 KB: somente leitura (evita perda de dados).");
            return Err("Arquivo >128 KB: somente leitura.");
        }
        if self.read_only {
            self.set_msg("Dispositivo somente leitura.");
            return Err("Dispositivo somente leitura.");
        }
        let mut rel_copy = [0u8; 224];
        let rn = self.rel_len as usize;
        rel_copy[..rn].copy_from_slice(&self.rel_path[..rn]);
        let target = core::str::from_utf8(&rel_copy[..rn]).unwrap_or("");
        let mut writer = if self.is_external {
            VfsWriter::create_external(target)?
        } else {
            VfsWriter::create(self.dev, target)?
        };
        writer.write_all(&self.buf[..self.len])?;
        drop(writer);
        self.dirty = false;
        self.saved_any = true;
        let mut msg_buf = [0u8; 64];
        let txt = fmt_into(
            &mut msg_buf,
            format_args!("Salvo {} ({} B)!", self.title_str(), self.len),
        );
        self.set_msg(txt);
        Ok(())
    }

    fn poll_repeat(&mut self, p0: PadHandle, dt: f32, idx: usize, btn: Btn) -> bool {
        if p0.just_pressed(btn) {
            self.hold_dir[idx] = 0.25;
            true
        } else if p0.down(btn) {
            self.hold_dir[idx] -= dt;
            if self.hold_dir[idx] <= 0.0 {
                self.hold_dir[idx] = 0.06;
                true
            } else {
                false
            }
        } else {
            self.hold_dir[idx] = 0.0;
            false
        }
    }

    pub fn handle_input(&mut self, p0: PadHandle, dt: f32) -> EditorOutcome {
        if self.confirm_discard {
            if p0.just_pressed(Btn::Cross) {
                if self.save().is_ok() {
                    self.active = false;
                    return EditorOutcome::Closed { saved: true };
                }
                self.confirm_discard = false;
            } else if p0.just_pressed(Btn::Square) {
                self.active = false;
                return EditorOutcome::Closed {
                    saved: self.saved_any,
                };
            } else if p0.just_pressed(Btn::Circle) {
                self.confirm_discard = false;
            }
            return EditorOutcome::None;
        }

        if p0.just_pressed(Btn::Start) {
            if let Err(e) = self.save() {
                self.set_msg(e);
            }
            return EditorOutcome::None;
        }
        if p0.just_pressed(Btn::Select) {
            self.fullscreen = !self.fullscreen;
        } else if p0.just_pressed(Btn::L3) {
            self.line_numbers = !self.line_numbers;
        }

        let up = self.poll_repeat(p0, dt, 0, Btn::Up);
        let down = self.poll_repeat(p0, dt, 1, Btn::Down);
        let left = self.poll_repeat(p0, dt, 2, Btn::Left);
        let right = self.poll_repeat(p0, dt, 3, Btn::Right);

        if self.kbd_open {
            if up {
                self.kbd_row = (self.kbd_row + KBD_ROWS - 1) % KBD_ROWS;
            } else if down {
                self.kbd_row = (self.kbd_row + 1) % KBD_ROWS;
            }
            if left {
                self.kbd_col = (self.kbd_col + KBD_COLS - 1) % KBD_COLS;
            } else if right {
                self.kbd_col = (self.kbd_col + 1) % KBD_COLS;
            }
            if p0.just_pressed(Btn::L2) || p0.just_pressed(Btn::R2) {
                self.kbd_page = self.kbd_page.next();
            } else if p0.just_pressed(Btn::Square) {
                self.backspace();
            } else if p0.just_pressed(Btn::L1) {
                self.insert_byte(KEY_SPACE);
            } else if p0.just_pressed(Btn::R1) {
                self.insert_byte(b'\n');
            } else if p0.just_pressed(Btn::Circle) || p0.just_pressed(Btn::Triangle) {
                self.kbd_open = false;
            } else if p0.just_pressed(Btn::Cross) {
                match self.key_at(self.kbd_row, self.kbd_col) {
                    0 => {}
                    KEY_DEL => self.backspace(),
                    KEY_ENTER => self.insert_byte(b'\n'),
                    ch => self.insert_byte(ch),
                }
            }
        } else {
            if up {
                self.move_vertical(-1);
            } else if down {
                self.move_vertical(1);
            }
            if left {
                self.move_left();
            } else if right {
                self.move_right();
            }

            if p0.just_pressed(Btn::L1) {
                self.backspace();
            } else if p0.just_pressed(Btn::R1) {
                self.insert_byte(b'\n');
            } else if p0.just_pressed(Btn::Square) {
                self.insert_byte(KEY_SPACE);
            } else if p0.just_pressed(Btn::Cross) || p0.just_pressed(Btn::Triangle) {
                if self.read_only {
                    self.set_msg("Somente leitura (nao e possivel editar).");
                } else {
                    self.kbd_open = true;
                }
            } else if p0.just_pressed(Btn::Circle) {
                if self.dirty && !self.read_only {
                    self.confirm_discard = true;
                } else {
                    self.active = false;
                    return EditorOutcome::Closed {
                        saved: self.saved_any,
                    };
                }
            }
        }

        self.ensure_visible(self.last_vis_rows.max(6), self.last_vis_cols.max(40));
        EditorOutcome::None
    }
}
