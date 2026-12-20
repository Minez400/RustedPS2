//! Interactive dropdown selector state (Language & PS2 Video Resolution) with live preview, save & revert.

use ps2::prelude::{Btn, PadHandle};

use crate::i18n::UiLang;
use crate::settings::FM_RESOLUTIONS;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DropdownKind {
    Language,
    Resolution,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DropdownAction {
    None,
    PreviewLang(UiLang),
    PreviewRes(usize),
    Save { kind: DropdownKind, idx: usize },
    Cancel { kind: DropdownKind, revert_idx: usize },
}

pub const BUILTIN_LANGS: [(UiLang, &str); 3] = [
    (UiLang::PtBr, "PT-BR - Portugues (Brasil)"),
    (UiLang::En, "ENG   - English"),
    (UiLang::Es, "ESP   - Espanol"),
];

pub const fn lang_index(lang: UiLang) -> usize {
    match lang {
        UiLang::PtBr => 0,
        UiLang::En => 1,
        UiLang::Es => 2,
        UiLang::Custom => 3,
    }
}

pub const fn lang_at(idx: usize) -> UiLang {
    match idx {
        0 => UiLang::PtBr,
        1 => UiLang::En,
        2 => UiLang::Es,
        _ => UiLang::Custom,
    }
}

pub struct DropdownState {
    pub active: bool,
    pub kind: DropdownKind,
    pub cursor: usize,
    pub saved_idx: usize,
    pub applied_idx: usize,
}

impl DropdownState {
    pub const fn new() -> Self {
        Self {
            active: false,
            kind: DropdownKind::Resolution,
            cursor: 0,
            saved_idx: 0,
            applied_idx: 0,
        }
    }

    pub fn open(&mut self, kind: DropdownKind, current_idx: usize) {
        self.active = true;
        self.kind = kind;
        self.cursor = current_idx;
        self.saved_idx = current_idx;
        self.applied_idx = current_idx;
    }

    pub const fn item_count(&self, has_custom_lang: bool) -> usize {
        match self.kind {
            DropdownKind::Language => {
                if has_custom_lang {
                    4
                } else {
                    3
                }
            }
            DropdownKind::Resolution => FM_RESOLUTIONS.len(),
        }
    }

    pub fn handle_input(&mut self, p0: PadHandle, has_custom_lang: bool) -> DropdownAction {
        let count = self.item_count(has_custom_lang);
        if count == 0 {
            self.active = false;
            return DropdownAction::None;
        }

        if p0.just_pressed(Btn::Up) {
            self.cursor = (self.cursor + count - 1) % count;
            return DropdownAction::None;
        }
        if p0.just_pressed(Btn::Down) {
            self.cursor = (self.cursor + 1) % count;
            return DropdownAction::None;
        }
        if p0.just_pressed(Btn::Cross) {
            self.applied_idx = self.cursor;
            return match self.kind {
                DropdownKind::Language => DropdownAction::PreviewLang(lang_at(self.cursor)),
                DropdownKind::Resolution => DropdownAction::PreviewRes(self.cursor),
            };
        }
        if p0.just_pressed(Btn::Start) {
            let idx = self.cursor;
            let kind = self.kind;
            self.applied_idx = idx;
            self.saved_idx = idx;
            self.active = false;
            return DropdownAction::Save { kind, idx };
        }
        if p0.just_pressed(Btn::Circle) || p0.just_pressed(Btn::Triangle) {
            let kind = self.kind;
            let revert_idx = self.saved_idx;
            self.active = false;
            return DropdownAction::Cancel { kind, revert_idx };
        }

        DropdownAction::None
    }
}
