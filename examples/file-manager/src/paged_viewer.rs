//! Streaming paged viewer (`4 KB` window + `SeekFrom`) for external PS2 files of any size.

use ps2::api::PadHandle;
use ps2::fs::SeekFrom;
use ps2::prelude::Btn;

use crate::pane_state::looks_binary;
use crate::vfs_helpers::{fmt_into, DeviceKind};
use crate::vfs_rw::VfsReader;

pub const VIEWER_PAGE_BYTES: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PreviewOutcome {
    None,
    Closed,
    SwitchToEditor,
}

pub struct PreviewState {
    pub active: bool,
    pub fullscreen: bool,
    pub hex_mode: bool,
    pub is_external: bool,
    pub dev: DeviceKind,
    pub target_path: [u8; 224],
    pub target_len: u8,
    pub title: [u8; 48],
    pub title_len: u8,
    pub save_title: [u8; 64],
    pub save_len: u8,
    pub info_banner: [u8; 88],
    pub info_len: u8,
    pub data: [u8; VIEWER_PAGE_BYTES],
    pub data_len: usize,
    pub page_offset: u64,
    pub total_size: u64,
    pub line_scroll: usize,
    pub last_vis_rows: usize,
    hold_up: f32,
    hold_down: f32,
}

impl PreviewState {
    pub const EMPTY: Self = Self {
        active: false,
        fullscreen: true,
        hex_mode: false,
        is_external: false,
        dev: DeviceKind::Host,
        target_path: [0; 224],
        target_len: 0,
        title: [0; 48],
        title_len: 0,
        save_title: [0; 64],
        save_len: 0,
        info_banner: [0; 88],
        info_len: 0,
        data: [0; VIEWER_PAGE_BYTES],
        data_len: 0,
        page_offset: 0,
        total_size: 0,
        line_scroll: 0,
        last_vis_rows: 21,
        hold_up: 0.0,
        hold_down: 0.0,
    };

    pub fn title_str(&self) -> &str {
        core::str::from_utf8(&self.title[..self.title_len as usize]).unwrap_or("")
    }

    pub fn save_title_str(&self) -> &str {
        core::str::from_utf8(&self.save_title[..self.save_len as usize]).unwrap_or("")
    }

    pub fn info_banner_str(&self) -> &str {
        core::str::from_utf8(&self.info_banner[..self.info_len as usize]).unwrap_or("")
    }

    pub fn open_file(
        &mut self,
        dev: DeviceKind,
        rel_or_full: &str,
        title: &str,
        size_hint: u64,
        is_external: bool,
    ) -> Result<(), &'static str> {
        let mut resolved_dev = dev;
        let mut rdr = if is_external {
            let (parsed_dev, r) = VfsReader::open_external(rel_or_full)?;
            if let Some(d) = parsed_dev {
                resolved_dev = d;
            }
            r
        } else {
            VfsReader::open(dev, rel_or_full)?
        };

        let real_size = rdr.measure_len().unwrap_or(size_hint);
        *self = Self::EMPTY;
        self.active = true;
        self.fullscreen = true;
        self.is_external = is_external;
        self.dev = resolved_dev;
        self.total_size = real_size.max(size_hint);

        let tb = title.as_bytes();
        let tn = tb.len().min(self.title.len());
        self.title[..tn].copy_from_slice(&tb[..tn]);
        self.title_len = tn as u8;

        let pb = rel_or_full.as_bytes();
        let pn = pb.len().min(self.target_path.len());
        self.target_path[..pn].copy_from_slice(&pb[..pn]);
        self.target_len = pn as u8;

        self.read_from_reader(&mut rdr, 0)?;
        self.hex_mode = looks_binary(&self.data[..self.data_len]);
        self.inspect_special_header();
        Ok(())
    }

    pub fn load_page(&mut self, offset: u64) -> Result<(), &'static str> {
        let clamped = if self.total_size == 0 {
            0
        } else {
            offset.min(self.total_size.saturating_sub(1))
        };
        let mut path_copy = [0u8; 224];
        let plen = self.target_len as usize;
        path_copy[..plen].copy_from_slice(&self.target_path[..plen]);
        let target = core::str::from_utf8(&path_copy[..plen]).unwrap_or("");
        let mut rdr = if self.is_external {
            VfsReader::open_external(target)?.1
        } else {
            VfsReader::open(self.dev, target)?
        };
        self.read_from_reader(&mut rdr, clamped)
    }

    fn read_from_reader(&mut self, rdr: &mut VfsReader, offset: u64) -> Result<(), &'static str> {
        let clamped_off = offset.min(i32::MAX as u64);
        if clamped_off > 0 {
            let _ = rdr.seek(SeekFrom::Set(clamped_off as i32))?;
        }
        let mut got = 0usize;
        while got < VIEWER_PAGE_BYTES {
            match rdr.read_chunk(&mut self.data[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) => {
                    if got == 0 {
                        return Err(e);
                    }
                    break;
                }
            }
        }
        self.data_len = got;
        self.page_offset = clamped_off;
        self.line_scroll = 0;
        Ok(())
    }

    fn inspect_special_header(&mut self) {
        let bytes = &self.data[..self.data_len];
        if bytes.len() >= 52 && &bytes[..4] == b"\x7FELF" {
            let entry = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
            let phnum = u16::from_le_bytes([bytes[44], bytes[45]]);
            let shnum = u16::from_le_bytes([bytes[48], bytes[49]]);
            let mut b = [0u8; 88];
            let s = fmt_into(
                &mut b,
                format_args!("ELF32 MIPS  Entry: 0x{:08X}  PH: {}  SH: {}", entry, phnum, shnum),
            );
            self.set_banner(s);
        } else if let Some(pos) = find_ascii_token(bytes, b"BOOT2") {
            let end = bytes[pos..]
                .iter()
                .position(|&c| c == b'\r' || c == b'\n')
                .map(|p| (pos + p).min(bytes.len()))
                .unwrap_or((pos + 64).min(bytes.len()));
            let slice = &bytes[pos..end];
            let n = slice.len().min(self.info_banner.len());
            self.info_banner[..n].copy_from_slice(&slice[..n]);
            self.info_len = n as u8;
        }
    }

    fn set_banner(&mut self, text: &str) {
        let tb = text.as_bytes();
        let n = tb.len().min(self.info_banner.len());
        self.info_banner[..n].copy_from_slice(&tb[..n]);
        self.info_len = n as u8;
    }

    pub fn text_line_count(&self) -> usize {
        if self.data_len == 0 {
            return 0;
        }
        1 + self.data[..self.data_len]
            .iter()
            .filter(|&&b| b == b'\n')
            .count()
    }

    pub fn hex_row_count(&self) -> usize {
        self.data_len.div_ceil(16)
    }

    pub fn max_line_scroll(&self) -> usize {
        let total = if self.hex_mode {
            self.hex_row_count()
        } else {
            self.text_line_count()
        };
        total.saturating_sub(self.last_vis_rows.max(1))
    }

    pub fn handle_input(&mut self, p0: PadHandle, dt: f32) -> PreviewOutcome {
        if p0.just_pressed(Btn::Circle) || p0.just_pressed(Btn::Triangle) {
            self.active = false;
            return PreviewOutcome::Closed;
        }
        if self.save_len > 0 {
            return PreviewOutcome::None;
        }
        if p0.just_pressed(Btn::Select) {
            self.fullscreen = !self.fullscreen;
        } else if p0.just_pressed(Btn::Cross) {
            self.hex_mode = !self.hex_mode;
            self.line_scroll = 0;
        } else if p0.just_pressed(Btn::Square) {
            self.active = false;
            return PreviewOutcome::SwitchToEditor;
        } else if p0.just_pressed(Btn::R2) {
            let next = self.page_offset.saturating_add(VIEWER_PAGE_BYTES as u64);
            if next < self.total_size {
                let _ = self.load_page(next);
            }
        } else if p0.just_pressed(Btn::L2) {
            let prev = self.page_offset.saturating_sub(VIEWER_PAGE_BYTES as u64);
            if prev != self.page_offset {
                let _ = self.load_page(prev);
            }
        } else if p0.just_pressed(Btn::L1) {
            if self.page_offset != 0 {
                let _ = self.load_page(0);
            } else {
                self.line_scroll = 0;
            }
        } else if p0.just_pressed(Btn::R1) {
            let last_page = (self.total_size.saturating_sub(1) / (VIEWER_PAGE_BYTES as u64))
                * (VIEWER_PAGE_BYTES as u64);
            if last_page != self.page_offset {
                let _ = self.load_page(last_page);
            } else {
                self.line_scroll = self.max_line_scroll();
            }
        }

        let up = poll_hold(p0, dt, Btn::Up, &mut self.hold_up);
        let down = poll_hold(p0, dt, Btn::Down, &mut self.hold_down);
        let max_sc = self.max_line_scroll();
        if up && self.line_scroll > 0 {
            self.line_scroll -= 1;
        } else if down && self.line_scroll < max_sc {
            self.line_scroll += 1;
        }

        PreviewOutcome::None
    }
}

fn poll_hold(p0: PadHandle, dt: f32, btn: Btn, timer: &mut f32) -> bool {
    if p0.just_pressed(btn) {
        *timer = 0.24;
        true
    } else if p0.down(btn) {
        *timer -= dt;
        if *timer <= 0.0 {
            *timer = 0.05;
            true
        } else {
            false
        }
    } else {
        *timer = 0.0;
        false
    }
}

fn find_ascii_token(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}
