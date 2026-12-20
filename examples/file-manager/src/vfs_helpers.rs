//! Shared value types, device metadata, sorting, Shift-JIS save title decoding, and formatting helpers.

use core::fmt::Write;

use ps2::draw::Rgba32;
use ps2::fs::MountPoint;
use ps2::mc::{McIconSys, McPort};
use ps2::prelude::{CYAN, GRAY, GREEN, ORANGE, YELLOW};

use crate::vfs_ops::VfsReader;

/// 64-byte aligned container matching the R5900 D-Cache line size to eliminate DMA cache-line tearing.
#[repr(C, align(64))]
pub struct Align64<T>(pub T);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Mc0,
    Mc1,
    Hdd0,
    Pfs0,
    Mass,
    Cdrom,
    Host,
}

pub const DEVICES: [DeviceKind; 7] = [
    DeviceKind::Mc0,
    DeviceKind::Mc1,
    DeviceKind::Hdd0,
    DeviceKind::Pfs0,
    DeviceKind::Mass,
    DeviceKind::Cdrom,
    DeviceKind::Host,
];

impl DeviceKind {
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Mc0 => "mc0:",
            Self::Mc1 => "mc1:",
            Self::Hdd0 => "hdd0:",
            Self::Pfs0 => "pfs0:",
            Self::Mass => "mass:",
            Self::Cdrom => "cdrom0:",
            Self::Host => "host:",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Mc0 => "Memory Card Slot 1",
            Self::Mc1 => "Memory Card Slot 2",
            Self::Hdd0 => "HD Interno PS2 (Particoes APA)",
            Self::Pfs0 => "Particao HDD Montada (PFS)",
            Self::Mass => "Pendrive USB FAT32 / exFAT",
            Self::Cdrom => "Leitor de CD / DVD",
            Self::Host => "Pasta Host PC (PCSX2 / PS2Link)",
        }
    }

    pub const fn mc_port(self) -> Option<McPort> {
        match self {
            Self::Mc0 => Some(McPort::SLOT0),
            Self::Mc1 => Some(McPort::SLOT1),
            _ => None,
        }
    }

    pub const fn mount_point(self) -> MountPoint {
        match self {
            Self::Mc0 => MountPoint::Mc0,
            Self::Mc1 => MountPoint::Mc1,
            Self::Hdd0 => MountPoint::Hdd0,
            Self::Pfs0 => MountPoint::Pfs0,
            Self::Mass => MountPoint::Mass,
            Self::Cdrom => MountPoint::Cdrom0,
            Self::Host => MountPoint::Host,
        }
    }

    pub const fn can_write(self) -> bool {
        !matches!(self, Self::Cdrom | Self::Hdd0)
    }

    pub const fn accent(self) -> Rgba32 {
        match self {
            Self::Mc0 => CYAN,
            Self::Mc1 => GREEN,
            Self::Hdd0 => YELLOW,
            Self::Pfs0 => CYAN,
            Self::Mass => ORANGE,
            Self::Cdrom => GRAY,
            Self::Host => YELLOW,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    Name,
    Size,
    Kind,
}

impl SortMode {
    pub const fn next(self) -> Self {
        match self {
            Self::Name => Self::Size,
            Self::Size => Self::Kind,
            Self::Kind => Self::Name,
        }
    }
}

#[derive(Clone, Copy)]
pub struct FileItem {
    pub name: [u8; 48],
    pub name_len: u8,
    pub size: u32,
    pub is_dir: bool,
    pub is_parent: bool,
    pub selected: bool,
    pub attr: u16,
    pub mod_ymd: [u16; 3],
}

impl FileItem {
    pub const EMPTY: Self = Self {
        name: [0; 48],
        name_len: 0,
        size: 0,
        is_dir: false,
        is_parent: false,
        selected: false,
        attr: 0,
        mod_ymd: [0; 3],
    };

    pub fn from_name(
        name: &str,
        size: u32,
        is_dir: bool,
        is_parent: bool,
        attr: u16,
        mod_ymd: [u16; 3],
    ) -> Self {
        let mut out = Self::EMPTY;
        let bytes = name.as_bytes();
        let n = bytes.len().min(out.name.len());
        out.name[..n].copy_from_slice(&bytes[..n]);
        out.name_len = n as u8;
        out.size = size;
        out.is_dir = is_dir;
        out.is_parent = is_parent;
        out.attr = attr;
        out.mod_ymd = mod_ymd;
        out
    }

    pub fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len as usize]).unwrap_or("")
    }

    pub fn kind_tag(&self) -> &'static str {
        if self.is_parent {
            return "UP ";
        }
        if (self.attr & 0x4000) != 0 {
            return "PRT";
        }
        if self.is_dir {
            return "DIR";
        }
        let n = self.name_str();
        if ends_with_ci(n, ".elf") {
            "ELF"
        } else if ends_with_ci(n, ".irx") {
            "IRX"
        } else if ends_with_ci(n, ".sys") || ends_with_ci(n, ".ico") || ends_with_ci(n, ".psu") {
            "SAV"
        } else if ends_with_ci(n, ".iso") || ends_with_ci(n, ".bin") {
            "ISO"
        } else if ends_with_ci(n, ".txt")
            || ends_with_ci(n, ".cfg")
            || ends_with_ci(n, ".cnf")
            || ends_with_ci(n, ".ini")
            || ends_with_ci(n, ".toml")
        {
            "TXT"
        } else if ends_with_ci(n, ".png") || ends_with_ci(n, ".ps2tex") || ends_with_ci(n, ".bmp") {
            "IMG"
        } else {
            "BIN"
        }
    }
}

/// Decodes a `964`-byte PS2 `icon.sys` save title from Shift-JIS into readable ASCII.
pub fn try_read_save_title(dev: DeviceKind, folder_rel: &str, out: &mut [u8; 64]) -> usize {
    let mut icon_rel_buf = [0u8; 200];
    let icon_rel = join_rel(folder_rel, "icon.sys", &mut icon_rel_buf);
    let Ok(mut rdr) = VfsReader::open(dev, icon_rel) else {
        return 0;
    };
    let mut raw = [0u8; 964];
    let mut got = 0usize;
    while got < raw.len() {
        match rdr.read_chunk(&mut raw[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    let Ok(icon) = McIconSys::from_bytes(&raw[..got]) else {
        return 0;
    };
    let mut len = 0usize;
    for &sj in &icon.title {
        if sj == 0 || len >= out.len() {
            break;
        }
        let b0 = (sj & 0xFF) as u8;
        let b1 = (sj >> 8) as u8;
        let ch = if b0 == 0x82 && ((0x4F..=0x58).contains(&b1) || (0x60..=0x79).contains(&b1)) {
            b1 - 0x1F // 0-9 or A-Z
        } else if b0 == 0x82 && (0x81..=0x9A).contains(&b1) {
            b1 - 0x20 // a-z
        } else if sj == 0x4081 {
            b' '
        } else if sj == 0x7C81 {
            b'-'
        } else if sj == 0x4681 {
            b':'
        } else if sj == 0x5E81 {
            b'/'
        } else {
            b' '
        };
        out[len] = ch;
        len += 1;
    }
    len
}

pub fn sort_entries(entries: &mut [FileItem], count: usize, mode: SortMode) {
    let start = usize::from(count > 0 && entries[0].is_parent);
    if count <= start + 1 {
        return;
    }
    let mut i = start + 1;
    while i < count {
        let mut j = i;
        while j > start && comes_before(&entries[j], &entries[j - 1], mode) {
            entries.swap(j, j - 1);
            j -= 1;
        }
        i += 1;
    }
}

fn comes_before(a: &FileItem, b: &FileItem, mode: SortMode) -> bool {
    if a.is_parent != b.is_parent {
        return a.is_parent;
    }
    if a.is_dir != b.is_dir {
        return a.is_dir;
    }
    match mode {
        SortMode::Name => cmp_ci(a.name_str(), b.name_str()) == core::cmp::Ordering::Less,
        SortMode::Size => {
            if a.size != b.size {
                a.size > b.size
            } else {
                cmp_ci(a.name_str(), b.name_str()) == core::cmp::Ordering::Less
            }
        }
        SortMode::Kind => {
            let kt = a.kind_tag().cmp(b.kind_tag());
            if kt != core::cmp::Ordering::Equal {
                kt == core::cmp::Ordering::Less
            } else {
                cmp_ci(a.name_str(), b.name_str()) == core::cmp::Ordering::Less
            }
        }
    }
}

pub fn join_rel<'a>(base: &str, leaf: &str, buf: &'a mut [u8]) -> &'a str {
    if base.is_empty() {
        fmt_into(buf, format_args!("{}", leaf))
    } else {
        fmt_into(buf, format_args!("{}/{}", base, leaf))
    }
}

pub fn set_status_buf(buf: &mut [u8; 96], len: &mut usize, args: core::fmt::Arguments<'_>) {
    let s = fmt_into(buf, args);
    *len = s.len();
}

pub fn cmp_ci(a: &str, b: &str) -> core::cmp::Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let n = ab.len().min(bb.len());
    let mut i = 0;
    while i < n {
        let ca = ab[i].to_ascii_lowercase();
        let cb = bb[i].to_ascii_lowercase();
        if ca != cb {
            return ca.cmp(&cb);
        }
        i += 1;
    }
    ab.len().cmp(&bb.len())
}

pub fn ends_with_ci(s: &str, suffix: &str) -> bool {
    let sb = s.as_bytes();
    let xb = suffix.as_bytes();
    if sb.len() < xb.len() {
        return false;
    }
    sb[sb.len() - xb.len()..].eq_ignore_ascii_case(xb)
}

pub fn fmt_into<'a>(buf: &'a mut [u8], args: core::fmt::Arguments<'_>) -> &'a str {
    struct BufWriter<'b> {
        buf: &'b mut [u8],
        pos: usize,
    }
    impl Write for BufWriter<'_> {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            let b = s.as_bytes();
            let avail = self.buf.len().saturating_sub(self.pos);
            let mut n = b.len().min(avail);
            while n > 0 && !s.is_char_boundary(n) {
                n -= 1;
            }
            self.buf[self.pos..self.pos + n].copy_from_slice(&b[..n]);
            self.pos += n;
            Ok(())
        }
    }
    let mut w = BufWriter { buf, pos: 0 };
    let _ = w.write_fmt(args);
    let len = w.pos;
    core::str::from_utf8(&buf[..len]).unwrap_or("")
}
