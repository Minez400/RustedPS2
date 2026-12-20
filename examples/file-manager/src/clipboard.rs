//! Clipboard item buffer and fixed-capacity recursive transfer task descriptors.

use crate::vfs_ops::{join_rel, DeviceKind, FileItem};

pub const MAX_CLIPBOARD: usize = 32;
pub const MAX_JOB_STEPS: usize = 128;
pub const MAX_DIR_DEPTH: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TransferMode {
    Copy,
    Move,
    Delete,
}

#[derive(Clone, Copy)]
pub struct ClipEntry {
    pub rel_path: [u8; 160],
    pub rel_len: u8,
    pub leaf: [u8; 48],
    pub leaf_len: u8,
    pub is_dir: bool,
    pub size: u32,
}

impl ClipEntry {
    pub const EMPTY: Self = Self {
        rel_path: [0; 160],
        rel_len: 0,
        leaf: [0; 48],
        leaf_len: 0,
        is_dir: false,
        size: 0,
    };

    pub fn rel_str(&self) -> &str {
        core::str::from_utf8(&self.rel_path[..self.rel_len as usize]).unwrap_or("")
    }

    pub fn leaf_str(&self) -> &str {
        core::str::from_utf8(&self.leaf[..self.leaf_len as usize]).unwrap_or("")
    }
}

pub struct ClipboardSet {
    pub src_dev: DeviceKind,
    pub cut: bool,
    pub items: [ClipEntry; MAX_CLIPBOARD],
    pub count: usize,
}

impl ClipboardSet {
    pub const fn new() -> Self {
        Self {
            src_dev: DeviceKind::Mc0,
            cut: false,
            items: [ClipEntry::EMPTY; MAX_CLIPBOARD],
            count: 0,
        }
    }

    pub fn clear(&mut self) {
        self.count = 0;
        self.cut = false;
    }

    pub fn push_item(&mut self, dev: DeviceKind, base_rel: &str, item: &FileItem) {
        if self.count >= MAX_CLIPBOARD || item.is_parent {
            return;
        }
        self.src_dev = dev;
        let mut rbuf = [0u8; 160];
        let rel = join_rel(base_rel, item.name_str(), &mut rbuf);
        let mut slot = ClipEntry::EMPTY;
        let rb = rel.as_bytes();
        let rn = rb.len().min(slot.rel_path.len());
        slot.rel_path[..rn].copy_from_slice(&rb[..rn]);
        slot.rel_len = rn as u8;
        let lb = item.name_str().as_bytes();
        let ln = lb.len().min(slot.leaf.len());
        slot.leaf[..ln].copy_from_slice(&lb[..ln]);
        slot.leaf_len = ln as u8;
        slot.is_dir = item.is_dir;
        slot.size = item.size;
        self.items[self.count] = slot;
        self.count += 1;
    }
}

#[derive(Clone, Copy)]
pub(crate) struct StepTask {
    src_rel: [u8; 192],
    src_len: u8,
    dst_rel: [u8; 192],
    dst_len: u8,
    pub(crate) is_dir: bool,
    pub(crate) is_cleanup_unlink: bool,
    #[allow(dead_code)]
    size: u32,
}

impl StepTask {
    pub(crate) const EMPTY: Self = Self {
        src_rel: [0; 192],
        src_len: 0,
        dst_rel: [0; 192],
        dst_len: 0,
        is_dir: false,
        is_cleanup_unlink: false,
        size: 0,
    };

    pub(crate) fn from_paths(src: &str, dst: &str, is_dir: bool, cleanup: bool, size: u32) -> Self {
        let mut s = Self::EMPTY;
        let sb = src.as_bytes();
        let sn = sb.len().min(s.src_rel.len());
        s.src_rel[..sn].copy_from_slice(&sb[..sn]);
        s.src_len = sn as u8;
        let db = dst.as_bytes();
        let dn = db.len().min(s.dst_rel.len());
        s.dst_rel[..dn].copy_from_slice(&db[..dn]);
        s.dst_len = dn as u8;
        s.is_dir = is_dir;
        s.is_cleanup_unlink = cleanup;
        s.size = size;
        s
    }

    pub(crate) fn src_str(&self) -> &str {
        core::str::from_utf8(&self.src_rel[..self.src_len as usize]).unwrap_or("")
    }

    pub(crate) fn dst_str(&self) -> &str {
        core::str::from_utf8(&self.dst_rel[..self.dst_len as usize]).unwrap_or("")
    }
}

#[derive(Clone, Copy)]
pub(crate) struct DfsNode {
    src_rel: [u8; 192],
    src_len: u8,
    dst_rel: [u8; 192],
    dst_len: u8,
    pub(crate) depth: u8,
}

impl DfsNode {
    pub(crate) const EMPTY: Self = Self {
        src_rel: [0; 192],
        src_len: 0,
        dst_rel: [0; 192],
        dst_len: 0,
        depth: 0,
    };

    pub(crate) fn new(src: &str, dst: &str, depth: u8) -> Self {
        let mut n = Self::EMPTY;
        let sb = src.as_bytes();
        let sn = sb.len().min(n.src_rel.len());
        n.src_rel[..sn].copy_from_slice(&sb[..sn]);
        n.src_len = sn as u8;
        let db = dst.as_bytes();
        let dn = db.len().min(n.dst_rel.len());
        n.dst_rel[..dn].copy_from_slice(&db[..dn]);
        n.dst_len = dn as u8;
        n.depth = depth;
        n
    }

    pub(crate) fn src_str(&self) -> &str {
        core::str::from_utf8(&self.src_rel[..self.src_len as usize]).unwrap_or("")
    }

    pub(crate) fn dst_str(&self) -> &str {
        core::str::from_utf8(&self.dst_rel[..self.dst_len as usize]).unwrap_or("")
    }
}

pub enum JobTickResult {
    Running,
    Finished,
    Error(&'static str),
}

pub(crate) fn is_subpath_of(candidate: &str, ancestor: &str, case_insensitive: bool) -> bool {
    let eq = if case_insensitive {
        candidate.eq_ignore_ascii_case(ancestor)
    } else {
        candidate == ancestor
    };
    if eq {
        return true;
    }
    let cb = candidate.as_bytes();
    let ab = ancestor.as_bytes();
    if cb.len() <= ab.len() || cb[ab.len()] != b'/' {
        return false;
    }
    if case_insensitive {
        cb[..ab.len()].eq_ignore_ascii_case(ab)
    } else {
        &cb[..ab.len()] == ab
    }
}
