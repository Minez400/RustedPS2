//! OSK folder/rename handlers, MISC system utilities, file/save preview, and action menu dispatch.

use ps2::fs::{Fs, HddStatus, UsbMassStatus};
use ps2::prelude::PadHandle;
use ps2::screen::Screen;

use crate::browser::BrowserApp;
use crate::dropdown::{lang_at, lang_index, DropdownAction, DropdownKind};
use crate::osk::OskPurpose;
use crate::paged_viewer::PreviewState;
use crate::pane_state::ActionOp;
use crate::settings::{save_settings_ini, FM_RESOLUTIONS};
use crate::text_editor::TEXT_EDIT_CAP;
use crate::transfer::ClipboardSet;
use crate::vfs_ops::{
    fmt_into, format_hdd_apa, format_mc_slot, join_rel, make_dir, mount_hdd_driver, mount_usb_mass,
    set_status_buf, try_read_save_title, DeviceKind, FileItem, VfsReader,
};

impl BrowserApp {
    pub fn execute_misc_item(&mut self, index: usize) {
        match index {
            0 => self.go_up(),
            1 => self.hw_info = true,
            2 => self.confirm_format_mc = Some(0),
            3 => self.confirm_format_mc = Some(1),
            4 => self.trigger_mount_usb(),
            5 => self.trigger_mount_hdd(),
            6 => self.confirm_format_hdd = true,
            7 => {
                let _ = Fs::umount_pfs0();
                self.mounted_pfs_len = 0;
                self.set_status("Particao pfs0:/ desmontada.");
            }
            8 => {
                self.layout = self.layout.toggle();
                self.set_status("Modo de visualizacao alternado.");
            }
            9 => self.open_lang_dropdown(),
            10 => self.open_res_dropdown(),
            11 => self.open_osk_external_path(),
            _ => {}
        }
    }

    pub fn open_lang_dropdown(&mut self) {
        self.dropdown
            .open(DropdownKind::Language, lang_index(self.i18n.active));
    }

    pub fn open_res_dropdown(&mut self) {
        self.dropdown.open(DropdownKind::Resolution, self.res_idx);
    }

    fn apply_resolution_index(&mut self, idx: usize) {
        let clamped = idx.min(FM_RESOLUTIONS.len() - 1);
        self.res_idx = clamped;
        Screen::set_mode(FM_RESOLUTIONS[clamped].res);
        let _ = ps2::prelude::compact_vram();
    }

    pub fn handle_dropdown_input(&mut self, p0: PadHandle) {
        match self.dropdown.handle_input(p0, self.i18n.has_custom) {
            DropdownAction::None => {}
            DropdownAction::PreviewLang(lang) => {
                self.i18n.active = lang;
                set_status_buf(
                    &mut self.status,
                    &mut self.status_len,
                    format_args!("Idioma: {} ([Start] Salvar | [O] Cancelar)", lang.code()),
                );
            }
            DropdownAction::PreviewRes(idx) => {
                self.apply_resolution_index(idx);
                let label = FM_RESOLUTIONS[self.res_idx].label;
                set_status_buf(
                    &mut self.status,
                    &mut self.status_len,
                    format_args!("Resolucao: {} ([Start] Salvar | [O] Reverter)", label),
                );
            }
            DropdownAction::Save { kind, idx } => {
                match kind {
                    DropdownKind::Language => self.i18n.active = lang_at(idx),
                    DropdownKind::Resolution => self.apply_resolution_index(idx),
                }
                match save_settings_ini(self.i18n.active, self.res_idx) {
                    Ok(dest) => {
                        let res_key = FM_RESOLUTIONS[self.res_idx].key;
                        set_status_buf(
                            &mut self.status,
                            &mut self.status_len,
                            format_args!(
                                "Salvo ({} / {}) em {}",
                                self.i18n.active.code(),
                                res_key,
                                dest
                            ),
                        );
                    }
                    Err(e) => self.set_status(e),
                }
            }
            DropdownAction::Cancel { kind, revert_idx } => {
                match kind {
                    DropdownKind::Language => {
                        if lang_index(self.i18n.active) != revert_idx {
                            self.i18n.active = lang_at(revert_idx);
                        }
                    }
                    DropdownKind::Resolution => {
                        if self.res_idx != revert_idx {
                            self.apply_resolution_index(revert_idx);
                        }
                    }
                }
                self.set_status("Alteracao cancelada.");
            }
        }
    }

    pub fn open_osk_external_path(&mut self) {
        self.osk.open(OskPurpose::ExternalPath, "host:LEIAME.TXT");
    }

    pub fn confirm_mc_format(&mut self, port: usize) {
        self.confirm_format_mc = None;
        match format_mc_slot(port) {
            Ok(()) => {
                self.probe_mc_summaries();
                self.refresh_pane(0);
                self.refresh_pane(1);
                set_status_buf(
                    &mut self.status,
                    &mut self.status_len,
                    format_args!("Memory Card slot {} formatado!", port + 1),
                );
            }
            Err(e) => self.set_status(e),
        }
    }

    pub fn trigger_mount_usb(&mut self) {
        self.usb_status = mount_usb_mass();
        let mut msg_b = [0u8; 64];
        let msg = match self.usb_status {
            UsbMassStatus::Mounted => "USB mass:/ montado com sucesso!",
            UsbMassStatus::DriversMissing => "Sem drivers USB IRX (usbd/usbhdfsd).",
            _ => fmt_into(
                &mut msg_b,
                format_args!("Pendrive nao detectado ({:?}).", self.usb_status),
            ),
        };
        self.set_status(msg);
        self.refresh_active();
    }

    pub fn confirm_hdd_format(&mut self) {
        self.confirm_format_hdd = false;
        self.set_status("Formatando HD Interno em APA...");
        match format_hdd_apa() {
            Ok(()) => {
                self.hdd_status = HddStatus::Ready;
                self.mounted_pfs_len = 0;
                self.refresh_pane(0);
                self.refresh_pane(1);
                self.set_status("HD Interno formatado em APA! Abra hdd0:/");
            }
            Err(e) => {
                self.hdd_status = Fs::hdd_status();
                self.set_status(e);
            }
        }
    }

    pub fn trigger_mount_hdd(&mut self) {
        self.hdd_status = mount_hdd_driver();
        let msg = match self.hdd_status {
            HddStatus::Ready => "HD Interno PS2 (hdd0:) pronto!",
            HddStatus::Unformatted => "HD detectado, mas sem APA! Use MISC -> Formatar HD.",
            HddStatus::DriversMissing => "Sem drivers HDD/FILEXIO em irx/.",
            _ => "HD Interno nao respondeu no DEV9.",
        };
        self.set_status(msg);
        self.refresh_active();
    }

    pub fn open_osk_new_folder(&mut self) {
        if self.pane().at_device_root || self.pane().in_misc || !self.pane().device().can_write() {
            self.set_status("Entre em um dispositivo gravavel para criar pasta.");
            return;
        }
        self.osk.open(OskPurpose::NewFolder, "PASTA_01");
    }

    pub fn open_osk_new_file(&mut self) {
        if self.pane().at_device_root || self.pane().in_misc || !self.pane().device().can_write() {
            self.set_status("Entre em um dispositivo gravavel para criar arquivo.");
            return;
        }
        self.osk.open(OskPurpose::NewFile, "NOTAS.TXT");
    }

    pub fn open_osk_rename(&mut self) {
        if self.pane().at_device_root || self.pane().in_misc || !self.pane().device().can_write() {
            self.set_status("Dispositivo somente leitura.");
            return;
        }
        let Some(it) = self.pane().selected_item().copied() else {
            return;
        };
        if it.is_parent {
            return;
        }
        let nb = it.name_str().as_bytes();
        let n = nb.len().min(self.rename_target.len());
        self.rename_target[..n].copy_from_slice(&nb[..n]);
        self.rename_len = n as u8;
        self.rename_is_dir = it.is_dir;
        self.rename_size = it.size;
        self.osk.open(OskPurpose::Rename, it.name_str());
    }

    pub fn confirm_osk(&mut self, purpose: OskPurpose) {
        if matches!(purpose, OskPurpose::ExternalPath) {
            let mut ext = [0u8; 96];
            let txt = self.osk.text().trim();
            let mut en = txt.len().min(ext.len());
            while en > 0 && !txt.is_char_boundary(en) {
                en -= 1;
            }
            ext[..en].copy_from_slice(&txt.as_bytes()[..en]);
            let ext_path = core::str::from_utf8(&ext[..en]).unwrap_or("");
            if !ext_path.is_empty() {
                self.open_external_path(ext_path);
            }
            return;
        }

        let mut name_buf = [0u8; 48];
        let text = self.osk.text().trim();
        let mut n = text.len().min(47);
        while n > 0 && !text.is_char_boundary(n) {
            n -= 1;
        }
        name_buf[..n].copy_from_slice(&text.as_bytes()[..n]);
        let new_name = core::str::from_utf8(&name_buf[..n]).unwrap_or("");
        if new_name.is_empty() || new_name == "." || new_name == ".." {
            self.set_status("Nome invalido.");
            return;
        }

        let dev = self.pane().device();
        let mut base = [0u8; 160];
        let blen = self.pane().path_len;
        base[..blen].copy_from_slice(&self.pane().path[..blen]);
        let base_str = core::str::from_utf8(&base[..blen]).unwrap_or("");

        match purpose {
            OskPurpose::NewFolder => {
                let mut rel = [0u8; 192];
                let full = join_rel(base_str, new_name, &mut rel);
                match make_dir(dev, full) {
                    Ok(()) => {
                        self.refresh_active();
                        set_status_buf(
                            &mut self.status,
                            &mut self.status_len,
                            format_args!("Pasta criada: {}", new_name),
                        );
                    }
                    Err(e) => self.set_status(e),
                }
            }
            OskPurpose::NewFile => {
                let mut rel = [0u8; 192];
                let full = join_rel(base_str, new_name, &mut rel);
                self.editor.open_new(dev, full, new_name);
            }
            OskPurpose::ExternalPath => {}
            OskPurpose::Rename => {
                let old_name =
                    core::str::from_utf8(&self.rename_target[..self.rename_len as usize]).unwrap_or("");
                let ci = matches!(dev, DeviceKind::Mass | DeviceKind::Host);
                let same = if ci {
                    old_name.eq_ignore_ascii_case(new_name)
                } else {
                    old_name == new_name
                };
                if old_name.is_empty() || same {
                    if !old_name.is_empty() && ci && old_name != new_name {
                        self.set_status("Renomear apenas maiusculas/minusculas requer nome diferente.");
                    }
                    return;
                }
                let mut rename_clip = ClipboardSet::new();
                rename_clip.cut = true;
                let item = FileItem::from_name(
                    old_name,
                    self.rename_size,
                    self.rename_is_dir,
                    false,
                    0,
                    [0; 3],
                );
                rename_clip.push_item(dev, base_str, &item);
                if let Err(e) =
                    self.job
                        .start_copy_or_move(&rename_clip, dev, base_str, Some(new_name))
                {
                    self.set_status(e);
                }
            }
        }
    }

    pub fn open_external_path(&mut self, full_path: &str) {
        let leaf = full_path
            .rsplit(['/', '\\', ':'])
            .find(|s| !s.is_empty())
            .unwrap_or(full_path);
        match self
            .preview
            .open_file(DeviceKind::Host, full_path, leaf, 0, true)
        {
            Ok(()) => {}
            Err(e) => self.set_status(e),
        }
    }

    pub fn open_preview(&mut self) {
        if self.pane().at_device_root || self.pane().in_misc {
            return;
        }
        let Some(item) = self.pane().selected_item().copied() else {
            return;
        };
        if item.is_parent {
            return;
        }
        let dev = self.pane().device();
        let mut rel_buf = [0u8; 192];
        let rel = join_rel(self.pane().rel_path(), item.name_str(), &mut rel_buf);

        if item.is_dir {
            self.preview = PreviewState::EMPTY;
            let tb = item.name_str().as_bytes();
            let tn = tb.len().min(self.preview.title.len());
            self.preview.title[..tn].copy_from_slice(&tb[..tn]);
            self.preview.title_len = tn as u8;
            self.preview.total_size = u64::from(item.size);
            let slen = try_read_save_title(dev, rel, &mut self.preview.save_title);
            if slen > 0 {
                self.preview.save_len = slen as u8;
                self.preview.active = true;
            } else {
                self.set_status("Pasta sem icon.sys (use [X] para abrir).");
            }
            return;
        }

        if let Err(e) =
            self.preview
                .open_file(dev, rel, item.name_str(), u64::from(item.size), false)
        {
            self.set_status(e);
        }
    }

    pub fn open_text_editor(&mut self) {
        if self.pane().at_device_root || self.pane().in_misc {
            self.set_status("Selecione um arquivo dentro de um dispositivo.");
            return;
        }
        let Some(item) = self.pane().selected_item().copied() else {
            return;
        };
        if item.is_parent || item.is_dir {
            self.set_status("Selecione um arquivo (nao e possivel editar pasta).");
            return;
        }
        let dev = self.pane().device();
        let mut rel_buf = [0u8; 192];
        let rel = join_rel(self.pane().rel_path(), item.name_str(), &mut rel_buf);
        self.load_editor_target(dev, rel, item.name_str(), false);
    }

    pub fn open_editor_from_preview(&mut self) {
        let mut path_buf = [0u8; 224];
        let plen = self.preview.target_len as usize;
        path_buf[..plen].copy_from_slice(&self.preview.target_path[..plen]);
        let path = core::str::from_utf8(&path_buf[..plen]).unwrap_or("");
        let mut title_buf = [0u8; 48];
        let tlen = self.preview.title_len as usize;
        title_buf[..tlen].copy_from_slice(&self.preview.title[..tlen]);
        let title = core::str::from_utf8(&title_buf[..tlen]).unwrap_or("");
        self.load_editor_target(self.preview.dev, path, title, self.preview.is_external);
    }

    fn load_editor_target(
        &mut self,
        mut dev: DeviceKind,
        rel_or_full: &str,
        title: &str,
        is_external: bool,
    ) {
        let mut rdr = if is_external {
            match VfsReader::open_external(rel_or_full) {
                Ok((parsed, r)) => {
                    if let Some(d) = parsed {
                        dev = d;
                    }
                    r
                }
                Err(e) => {
                    self.set_status(e);
                    return;
                }
            }
        } else {
            match VfsReader::open(dev, rel_or_full) {
                Ok(r) => r,
                Err(e) => {
                    self.set_status(e);
                    return;
                }
            }
        };

        let mut got = 0usize;
        while got < TEXT_EDIT_CAP {
            let take = (TEXT_EDIT_CAP - got).min(self.job.dma_buf.0.len());
            match rdr.read_chunk(&mut self.job.dma_buf.0[..take]) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    self.editor.buf[got..got + n].copy_from_slice(&self.job.dma_buf.0[..n]);
                    got += n;
                }
            }
        }
        let mut probe = [0u8; 1];
        let more = got == TEXT_EDIT_CAP && matches!(rdr.read_chunk(&mut probe), Ok(n) if n > 0);
        drop(rdr);
        self.editor
            .open_loaded_in_place(dev, rel_or_full, title, got, more, is_external);
    }

    pub fn execute_action(&mut self, op: ActionOp) {
        self.menu.active = false;
        match op {
            ActionOp::EditText => self.open_text_editor(),
            ActionOp::NewFile => self.open_osk_new_file(),
            ActionOp::OpenExternal => self.open_osk_external_path(),
            ActionOp::Copy => self.copy_to_clipboard(false),
            ActionOp::Cut => self.copy_to_clipboard(true),
            ActionOp::Paste => self.start_paste(),
            ActionOp::NewFolder => self.open_osk_new_folder(),
            ActionOp::Rename => self.open_osk_rename(),
            ActionOp::Delete => {
                if !self.pane().at_device_root
                    && !self.pane().in_misc
                    && (self.pane().marked_count() > 0
                        || self.pane().selected_item().is_some_and(|i| !i.is_parent))
                {
                    self.confirm_delete = true;
                }
            }
            ActionOp::ToggleMarkAll => {
                if self.pane().marked_count() > 0 {
                    self.pane_mut().clear_marks();
                } else {
                    self.pane_mut().select_all();
                }
            }
            ActionOp::RefreshAll => {
                self.usb_status = mount_usb_mass();
                self.hdd_status = mount_hdd_driver();
                self.probe_mc_summaries();
                self.refresh_active();
                self.set_status("Dispositivos atualizados.");
            }
        }
    }
}
