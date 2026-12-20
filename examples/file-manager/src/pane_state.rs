//! Explorer pane state, PS2 device-root / MISC navigation, layout mode, and preview buffer.

use ps2::mc::McCardInfo;

use crate::i18n::TextId;
use crate::vfs_ops::{DeviceKind, FileItem, SortMode, DEVICES, MAX_ENTRIES};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LayoutMode {
    UleClassic,
    DualPane,
}

impl LayoutMode {
    pub const fn toggle(self) -> Self {
        match self {
            Self::UleClassic => Self::DualPane,
            Self::DualPane => Self::UleClassic,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActionOp {
    EditText,
    NewFile,
    OpenExternal,
    Copy,
    Cut,
    Paste,
    NewFolder,
    Rename,
    Delete,
    ToggleMarkAll,
    RefreshAll,
}

pub const ACTION_ITEMS: [(ActionOp, TextId); 11] = [
    (ActionOp::EditText, TextId::ActEdit),
    (ActionOp::NewFile, TextId::ActNewFile),
    (ActionOp::OpenExternal, TextId::ActOpenExt),
    (ActionOp::Copy, TextId::ActCopy),
    (ActionOp::Cut, TextId::ActCut),
    (ActionOp::Paste, TextId::ActPaste),
    (ActionOp::NewFolder, TextId::ActNewFolder),
    (ActionOp::Rename, TextId::ActRename),
    (ActionOp::Delete, TextId::ActDelete),
    (ActionOp::ToggleMarkAll, TextId::ActMarkAll),
    (ActionOp::RefreshAll, TextId::ActRefresh),
];

pub const MISC_ITEMS: [Option<TextId>; 12] = [
    None,
    Some(TextId::MiscHwInfo),
    Some(TextId::MiscFmt0),
    Some(TextId::MiscFmt1),
    Some(TextId::MiscUsb),
    Some(TextId::MiscHdd),
    Some(TextId::MiscFmtHdd),
    Some(TextId::MiscUmountPfs),
    Some(TextId::MiscDualPane),
    Some(TextId::MiscLang),
    Some(TextId::MiscRes),
    Some(TextId::MiscOpenExt),
];

pub struct ActionMenu {
    pub active: bool,
    pub cursor: usize,
}

impl ActionMenu {
    pub const fn new() -> Self {
        Self {
            active: false,
            cursor: 0,
        }
    }
}

pub struct PaneState {
    pub at_device_root: bool,
    pub in_misc: bool,
    pub device_idx: usize,
    pub entries: [FileItem; MAX_ENTRIES],
    pub count: usize,
    pub selected: usize,
    pub scroll: usize,
    pub path: [u8; 160],
    pub path_len: usize,
    pub sort: SortMode,
    pub mc_info: Option<McCardInfo>,
}

impl PaneState {
    pub const fn new(device_idx: usize, at_device_root: bool) -> Self {
        Self {
            at_device_root,
            in_misc: false,
            device_idx,
            entries: [FileItem::EMPTY; MAX_ENTRIES],
            count: 0,
            selected: 0,
            scroll: 0,
            path: [0; 160],
            path_len: 0,
            sort: SortMode::Name,
            mc_info: None,
        }
    }

    pub fn device(&self) -> DeviceKind {
        DEVICES[self.device_idx]
    }

    pub fn rel_path(&self) -> &str {
        core::str::from_utf8(&self.path[..self.path_len]).unwrap_or("")
    }

    pub fn populate_virtual_root(&mut self) {
        if self.in_misc {
            for (i, _) in MISC_ITEMS.iter().enumerate() {
                let is_parent = i == 0;
                let mut item = FileItem::from_name("..", 0, is_parent, is_parent, 0x2000, [0; 3]);
                if is_parent {
                    item.attr = 0;
                }
                self.entries[i] = item;
            }
            self.count = MISC_ITEMS.len();
        } else {
            for (i, d) in DEVICES.iter().enumerate() {
                self.entries[i] = FileItem::from_name(d.prefix(), 0, true, false, 0x1000, [0; 3]);
            }
            let misc_idx = DEVICES.len();
            self.entries[misc_idx] = FileItem::from_name("MISC/", 0, true, false, 0x2000, [0; 3]);
            self.count = DEVICES.len() + 1;
        }
        if self.selected >= self.count {
            self.selected = self.count.saturating_sub(1);
        }
    }

    pub fn selected_item(&self) -> Option<&FileItem> {
        if self.count > 0 && self.selected < self.count {
            Some(&self.entries[self.selected])
        } else {
            None
        }
    }

    pub fn marked_count(&self) -> usize {
        if self.at_device_root || self.in_misc {
            return 0;
        }
        self.entries[..self.count]
            .iter()
            .filter(|e| e.selected && !e.is_parent)
            .count()
    }

    pub fn clear_marks(&mut self) {
        for e in &mut self.entries[..self.count] {
            e.selected = false;
        }
    }

    pub fn select_all(&mut self) {
        if self.at_device_root || self.in_misc {
            return;
        }
        for e in &mut self.entries[..self.count] {
            if !e.is_parent {
                e.selected = true;
            }
        }
    }

    pub fn toggle_current_mark(&mut self) {
        if self.at_device_root || self.in_misc {
            return;
        }
        if let Some(item) = self.entries.get_mut(self.selected) {
            if !item.is_parent {
                item.selected = !item.selected;
            }
        }
        if self.selected + 1 < self.count {
            self.selected += 1;
        }
    }

    pub fn ensure_scroll(&mut self, visible_rows: usize) {
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + visible_rows {
            self.scroll = self.selected + 1 - visible_rows;
        }
    }
}

pub(crate) fn looks_binary(bytes: &[u8]) -> bool {
    let n = bytes.len().min(64);
    let mut i = 0usize;
    while i < n {
        let b = bytes[i];
        if b == 0 || (b < 0x20 && b != b'\n' && b != b'\r' && b != b'\t') {
            return true;
        }
        i += 1;
    }
    false
}
