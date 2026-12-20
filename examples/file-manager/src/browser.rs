//! Single/dual-pane PS2 FileBrowser explorer state, navigation, clipboard, and transfer driver.

use ps2::fs::{Fs, HddStatus, UsbMassStatus};
use ps2::mc::McCardInfo;

use crate::dropdown::DropdownState;
use crate::i18n::{LangStore, TextId, UiLang};
use crate::osk::OskState;
use crate::paged_viewer::PreviewState;
pub use crate::pane_state::{ActionMenu, LayoutMode, PaneState, ACTION_ITEMS};
use crate::settings::{load_settings_ini, FM_RESOLUTIONS};
use crate::text_editor::TextEditorState;
use crate::transfer::{ClipboardSet, JobTickResult, TransferJob};
use crate::vfs_ops::{
    init_native_iop_core, mount_usb_mass, scan_directory, set_status_buf, sort_entries, DeviceKind,
    FileItem, DEVICES,
};

pub struct BrowserApp {
    pub panes: [PaneState; 2],
    pub active_pane: usize,
    pub layout: LayoutMode,
    pub usb_status: UsbMassStatus,
    pub hdd_status: HddStatus,
    pub mc_infos: [Option<McCardInfo>; 2],
    pub iop_info: Option<ps2::raw::io::iop_bridge::CoreInfoReply>,
    pub mounted_pfs: [u8; 48],
    pub mounted_pfs_len: usize,
    pub status: [u8; 96],
    pub status_len: usize,
    pub clipboard: ClipboardSet,
    pub job: TransferJob,
    pub menu: ActionMenu,
    pub dropdown: DropdownState,
    pub preview: PreviewState,
    pub editor: TextEditorState,
    pub osk: OskState,
    pub i18n: LangStore,
    pub res_idx: usize,
    pub confirm_delete: bool,
    pub confirm_format_mc: Option<usize>,
    pub confirm_format_hdd: bool,
    pub hw_info: bool,
    pub(crate) rename_target: [u8; 48],
    pub(crate) rename_len: u8,
    pub(crate) rename_is_dir: bool,
    pub(crate) rename_size: u32,
}

impl BrowserApp {
    pub const fn new() -> Self {
        Self {
            // Pane 0 starts on the PS2 device root; Pane 1 defaults to mass:/ for dual-pane copy.
            panes: [PaneState::new(0, true), PaneState::new(4, false)],
            active_pane: 0,
            layout: LayoutMode::UleClassic,
            usb_status: UsbMassStatus::NotInitialized,
            hdd_status: HddStatus::NotInitialized,
            mc_infos: [None, None],
            iop_info: None,
            mounted_pfs: [0; 48],
            mounted_pfs_len: 0,
            status: [0; 96],
            status_len: 0,
            clipboard: ClipboardSet::new(),
            job: TransferJob::new(),
            menu: ActionMenu::new(),
            dropdown: DropdownState::new(),
            preview: PreviewState::EMPTY,
            editor: TextEditorState::new(),
            osk: OskState::new(),
            i18n: LangStore::new(),
            res_idx: 0,
            confirm_delete: false,
            confirm_format_mc: None,
            confirm_format_hdd: false,
            hw_info: false,
            rename_target: [0; 48],
            rename_len: 0,
            rename_is_dir: false,
            rename_size: 0,
        }
    }

    pub fn pane(&self) -> &PaneState {
        &self.panes[self.active_pane]
    }

    pub fn pane_mut(&mut self) -> &mut PaneState {
        &mut self.panes[self.active_pane]
    }

    pub fn mounted_pfs_str(&self) -> &str {
        core::str::from_utf8(&self.mounted_pfs[..self.mounted_pfs_len]).unwrap_or("")
    }

    pub fn status_str(&self) -> &str {
        core::str::from_utf8(&self.status[..self.status_len]).unwrap_or("")
    }

    pub fn set_status(&mut self, msg: &str) {
        set_status_buf(&mut self.status, &mut self.status_len, format_args!("{}", msg));
    }

    pub fn init_mounts(&mut self) {
        self.iop_info = init_native_iop_core();
        self.usb_status = mount_usb_mass();
        self.probe_mc_summaries();
        self.load_external_configs();
        self.refresh_pane(0);
        self.refresh_pane(1);
        let ready = self.i18n.t(TextId::StatusReady);
        set_status_buf(&mut self.status, &mut self.status_len, format_args!("{}", ready));
    }

    pub fn load_external_configs(&mut self) {
        let lang_candidates = [
            "host:LANG.INI",
            "host0:LANG.INI",
            "mass:/LANG.INI",
            "mc0:/RUSTEDPS2/LANG.INI",
        ];
        for path in lang_candidates {
            if let Ok((_, mut rdr)) = crate::vfs_ops::VfsReader::open_external(path) {
                let mut got = 0usize;
                while got < self.job.dma_buf.0.len() {
                    match rdr.read_chunk(&mut self.job.dma_buf.0[got..]) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => got += n,
                    }
                }
                if self.i18n.load_external_lang_ini(&self.job.dma_buf.0[..got]) > 0 {
                    break;
                }
            }
        }

        let saved = load_settings_ini();
        if let Some(lang) = saved.lang {
            if !matches!(lang, UiLang::Custom) || self.i18n.has_custom {
                self.i18n.active = lang;
            }
        }
        if let Some(idx) = saved.res_idx {
            if idx < FM_RESOLUTIONS.len() {
                self.res_idx = idx;
                if idx != 0 {
                    ps2::screen::Screen::set_mode(FM_RESOLUTIONS[idx].res);
                    let _ = ps2::prelude::compact_vram();
                }
            }
        }
    }

    pub fn probe_mc_summaries(&mut self) {
        if let Ok(i0) = ps2::mc::McPort::SLOT0.info() {
            self.mc_infos[0] = Some(i0);
        }
        if let Ok(i1) = ps2::mc::McPort::SLOT1.info() {
            self.mc_infos[1] = Some(i1);
        }
    }

    pub fn refresh_active(&mut self) {
        self.refresh_pane(self.active_pane);
    }

    pub fn refresh_pane(&mut self, idx: usize) {
        let pane = &mut self.panes[idx];
        if pane.at_device_root || pane.in_misc {
            pane.populate_virtual_root();
            return;
        }

        let dev = pane.device();
        let mut rel_copy = [0u8; 160];
        let rlen = pane.path_len;
        rel_copy[..rlen].copy_from_slice(&pane.path[..rlen]);
        let rel_str = core::str::from_utf8(&rel_copy[..rlen]).unwrap_or("");

        let (count, mc_info, usb_st, hdd_st) = scan_directory(
            dev,
            rel_str,
            &mut pane.entries,
            &mut self.status,
            &mut self.status_len,
        );
        pane.count = count;
        pane.mc_info = mc_info;
        if let Some(info) = mc_info {
            if matches!(dev, DeviceKind::Mc0) {
                self.mc_infos[0] = Some(info);
            } else if matches!(dev, DeviceKind::Mc1) {
                self.mc_infos[1] = Some(info);
            }
        }
        self.usb_status = usb_st;
        self.hdd_status = hdd_st;
        sort_entries(&mut pane.entries, count, pane.sort);
        if pane.selected >= pane.count {
            pane.selected = pane.count.saturating_sub(1);
        }
        if pane.scroll > pane.selected {
            pane.scroll = pane.selected;
        }
    }

    pub fn switch_device(&mut self, dev_idx: usize) {
        let idx = self.active_pane;
        let pane = &mut self.panes[idx];
        pane.at_device_root = false;
        pane.in_misc = false;
        pane.device_idx = dev_idx % DEVICES.len();
        pane.path_len = 0;
        pane.selected = 0;
        pane.scroll = 0;
        self.refresh_pane(idx);
    }

    pub fn enter_selected(&mut self) {
        if self.pane().at_device_root {
            let sel = self.pane().selected;
            if sel < DEVICES.len() {
                self.switch_device(sel);
            } else {
                let p = self.pane_mut();
                p.at_device_root = false;
                p.in_misc = true;
                p.selected = 0;
                p.scroll = 0;
                p.populate_virtual_root();
                self.set_status("MISC/ — Ferramentas de sistema e Memory Card.");
            }
            return;
        }

        if self.pane().in_misc {
            self.execute_misc_item(self.pane().selected);
            return;
        }

        let Some(item) = self.pane().selected_item().copied() else {
            return;
        };
        if item.is_parent {
            self.go_up();
            return;
        }

        // In `hdd0:/`, entering a partition automatically mounts it to `pfs0:/`.
        if matches!(self.pane().device(), DeviceKind::Hdd0) {
            let part = item.name_str();
            match Fs::mount_pfs0(part) {
                Ok(()) => {
                    let b = part.as_bytes();
                    let n = b.len().min(self.mounted_pfs.len());
                    self.mounted_pfs[..n].copy_from_slice(&b[..n]);
                    self.mounted_pfs_len = n;
                    self.switch_device(3); // DeviceKind::Pfs0
                    set_status_buf(
                        &mut self.status,
                        &mut self.status_len,
                        format_args!("Particao {} montada em pfs0:/", part),
                    );
                }
                Err(_) => self.set_status("Falha ao montar particao PFS (ps2fs)."),
            }
            return;
        }

        if item.is_dir {
            let pane = self.pane_mut();
            let cur = pane.path_len;
            let slash = usize::from(cur > 0);
            let nb = item.name_str().as_bytes();
            if cur + slash + nb.len() < pane.path.len() {
                if slash == 1 {
                    pane.path[cur] = b'/';
                }
                pane.path[cur + slash..cur + slash + nb.len()].copy_from_slice(nb);
                pane.path_len = cur + slash + nb.len();
                pane.selected = 0;
                pane.scroll = 0;
                self.refresh_active();
            } else {
                self.set_status("Caminho muito longo.");
            }
        } else {
            self.open_preview();
        }
    }

    pub fn go_up(&mut self) {
        if self.pane().at_device_root {
            return;
        }
        if self.pane().in_misc {
            let p = self.pane_mut();
            p.in_misc = false;
            p.at_device_root = true;
            p.selected = DEVICES.len();
            p.scroll = 0;
            p.populate_virtual_root();
            return;
        }

        let pane = self.pane_mut();
        if pane.path_len == 0 {
            if matches!(pane.device(), DeviceKind::Pfs0) {
                // Step back from `pfs0:/` root to `hdd0:/` partition list.
                pane.device_idx = 2; // Hdd0
                pane.selected = 0;
                pane.scroll = 0;
                self.refresh_active();
            } else {
                let prev_dev = pane.device_idx;
                pane.at_device_root = true;
                pane.selected = prev_dev;
                pane.scroll = 0;
                pane.populate_virtual_root();
            }
            return;
        }
        let s = &pane.path[..pane.path_len];
        if let Some(pos) = s.iter().rposition(|&c| c == b'/') {
            pane.path_len = pos;
        } else {
            pane.path_len = 0;
        }
        pane.selected = 0;
        pane.scroll = 0;
        self.refresh_active();
    }

    pub fn copy_to_clipboard(&mut self, cut: bool) {
        if self.pane().at_device_root || self.pane().in_misc {
            self.set_status("Entre em um dispositivo para copiar arquivos.");
            return;
        }
        let pane_idx = self.active_pane;
        let dev = self.panes[pane_idx].device();
        if cut && !dev.can_write() {
            self.set_status("Dispositivo somente leitura.");
            return;
        }
        let mut base = [0u8; 160];
        let blen = self.panes[pane_idx].path_len;
        base[..blen].copy_from_slice(&self.panes[pane_idx].path[..blen]);
        let base_str = core::str::from_utf8(&base[..blen]).unwrap_or("");

        self.clipboard.clear();
        self.clipboard.cut = cut;

        let count = self.panes[pane_idx].count;
        for i in 0..count {
            let it = self.panes[pane_idx].entries[i];
            if it.selected && !it.is_parent {
                self.clipboard.push_item(dev, base_str, &it);
            }
        }
        if self.clipboard.count == 0 {
            if let Some(it) = self.panes[pane_idx].selected_item().copied() {
                self.clipboard.push_item(dev, base_str, &it);
            }
        }

        if self.clipboard.count > 0 {
            let verb = if cut { "Recortados" } else { "Copiados" };
            set_status_buf(
                &mut self.status,
                &mut self.status_len,
                format_args!("{}: {} item(ns) de {}", verb, self.clipboard.count, dev.prefix()),
            );
        } else {
            self.set_status("Nada selecionado para copiar.");
        }
    }

    pub fn start_paste(&mut self) {
        if self.pane().at_device_root || self.pane().in_misc {
            self.set_status("Entre na pasta de destino antes de colar.");
            return;
        }
        let dst_dev = self.pane().device();
        let mut dst_base = [0u8; 160];
        let blen = self.pane().path_len;
        dst_base[..blen].copy_from_slice(&self.pane().path[..blen]);
        let dst_str = core::str::from_utf8(&dst_base[..blen]).unwrap_or("");

        match self.job.start_copy_or_move(&self.clipboard, dst_dev, dst_str, None) {
            Ok(()) => {}
            Err(e) => self.set_status(e),
        }
    }

    pub fn start_delete(&mut self) {
        self.confirm_delete = false;
        if self.pane().at_device_root || self.pane().in_misc {
            return;
        }
        let pane_idx = self.active_pane;
        let dev = self.panes[pane_idx].device();
        let mut base = [0u8; 160];
        let blen = self.panes[pane_idx].path_len;
        base[..blen].copy_from_slice(&self.panes[pane_idx].path[..blen]);
        let base_str = core::str::from_utf8(&base[..blen]).unwrap_or("");

        let mut list = [FileItem::EMPTY; 32];
        let mut n = 0usize;
        for &it in self.panes[pane_idx].entries.iter().take(self.panes[pane_idx].count) {
            if it.selected && !it.is_parent && n < list.len() {
                list[n] = it;
                n += 1;
            }
        }
        if n == 0 {
            if let Some(it) = self.panes[pane_idx].selected_item().copied() {
                if !it.is_parent {
                    list[0] = it;
                    n = 1;
                }
            }
        }
        if n == 0 {
            self.set_status("Nada selecionado para excluir.");
            return;
        }
        if let Err(e) = self.job.start_delete(dev, base_str, &list[..n]) {
            self.set_status(e);
        }
    }

    pub fn tick_transfer(&mut self) {
        if !self.job.active {
            return;
        }
        match self.job.tick() {
            JobTickResult::Running => {}
            JobTickResult::Finished => {
                if self.job.clear_clipboard {
                    self.clipboard.clear();
                }
                let kb = self.job.bytes_done / 1024;
                set_status_buf(
                    &mut self.status,
                    &mut self.status_len,
                    format_args!("Concluido: {} item(ns), {} KB.", self.job.items_done, kb),
                );
                self.probe_mc_summaries();
                self.refresh_pane(0);
                self.refresh_pane(1);
            }
            JobTickResult::Error(e) => {
                self.set_status(e);
                self.refresh_pane(0);
                self.refresh_pane(1);
            }
        }
    }
}
