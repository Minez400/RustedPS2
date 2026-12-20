//! Zero-alloc multi-language UI catalog (`PT-BR`, `EN`, `ES`) + external `LANG.INI` loader.

use crate::encoding::{decode_display_ascii, strip_utf8_bom};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UiLang {
    PtBr,
    En,
    Es,
    Custom,
}

impl UiLang {
    pub const fn code(self) -> &'static str {
        match self {
            Self::PtBr => "PT-BR",
            Self::En => "ENG",
            Self::Es => "ESP",
            Self::Custom => "EXT",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("PT-BR") || trimmed.eq_ignore_ascii_case("PTBR") {
            Some(Self::PtBr)
        } else if trimmed.eq_ignore_ascii_case("ENG") || trimmed.eq_ignore_ascii_case("EN") {
            Some(Self::En)
        } else if trimmed.eq_ignore_ascii_case("ESP") || trimmed.eq_ignore_ascii_case("ES") {
            Some(Self::Es)
        } else if trimmed.eq_ignore_ascii_case("EXT") || trimmed.eq_ignore_ascii_case("CUSTOM") {
            Some(Self::Custom)
        } else {
            None
        }
    }
}

#[repr(usize)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextId {
    DevRootHeader = 0,
    MiscHeader,
    ActionMenuTitle,
    ActionCloseHint,
    PreviewModeSave,
    PreviewModeText,
    SaveTitleLabel,
    SaveOpenHint,
    PreviewHintSave,
    PreviewHintMain,
    FooterBar,
    StatusReady,
    EmptyFolder,
    ActEdit,
    ActNewFile,
    ActOpenExt,
    ActCopy,
    ActCut,
    ActPaste,
    ActNewFolder,
    ActRename,
    ActDelete,
    ActMarkAll,
    ActRefresh,
    MiscHwInfo,
    MiscFmt0,
    MiscFmt1,
    MiscUsb,
    MiscHdd,
    MiscFmtHdd,
    MiscUmountPfs,
    MiscDualPane,
    MiscLang,
    MiscRes,
    MiscOpenExt,
    Count,
}

const TEXT_COUNT: usize = TextId::Count as usize;

impl TextId {
    const fn ini_key(self) -> &'static str {
        match self {
            Self::DevRootHeader => "DEV_ROOT_HEADER",
            Self::MiscHeader => "MISC_HEADER",
            Self::ActionMenuTitle => "MENU_TITLE",
            Self::ActionCloseHint => "MENU_HINT",
            Self::PreviewModeSave => "PV_MODE_SAVE",
            Self::PreviewModeText => "PV_MODE_TEXT",
            Self::SaveTitleLabel => "PV_SAVE_TITLE",
            Self::SaveOpenHint => "PV_SAVE_HINT",
            Self::PreviewHintSave => "PV_HINT_SAVE",
            Self::PreviewHintMain => "PV_HINT_MAIN",
            Self::FooterBar => "FOOTER_BAR",
            Self::StatusReady => "STATUS_READY",
            Self::EmptyFolder => "EMPTY_FOLDER",
            Self::ActEdit => "ACT_EDIT",
            Self::ActNewFile => "ACT_NEW_FILE",
            Self::ActOpenExt => "ACT_OPEN_EXT",
            Self::ActCopy => "ACT_COPY",
            Self::ActCut => "ACT_CUT",
            Self::ActPaste => "ACT_PASTE",
            Self::ActNewFolder => "ACT_NEW_FOLDER",
            Self::ActRename => "ACT_RENAME",
            Self::ActDelete => "ACT_DELETE",
            Self::ActMarkAll => "ACT_MARK_ALL",
            Self::ActRefresh => "ACT_REFRESH",
            Self::MiscHwInfo => "MISC_HW_INFO",
            Self::MiscFmt0 => "MISC_FMT_MC0",
            Self::MiscFmt1 => "MISC_FMT_MC1",
            Self::MiscUsb => "MISC_USB",
            Self::MiscHdd => "MISC_HDD",
            Self::MiscFmtHdd => "MISC_FMT_HDD",
            Self::MiscUmountPfs => "MISC_UMOUNT_PFS",
            Self::MiscDualPane => "MISC_DUAL_PANE",
            Self::MiscLang => "MISC_LANG",
            Self::MiscRes => "MISC_RES",
            Self::MiscOpenExt => "MISC_OPEN_EXT",
            Self::Count => "",
        }
    }

    const fn by_index(self, lang: UiLang) -> &'static str {
        let idx = self as usize;
        match lang {
            UiLang::PtBr | UiLang::Custom => PT_BR[idx],
            UiLang::En => EN[idx],
            UiLang::Es => ES[idx],
        }
    }
}

const PT_BR: [&str; TEXT_COUNT] = [
    "/ (Dispositivos PS2)",
    "MISC/  Ferramentas",
    "ACOES",
    "[X] Executar      [O / ^] Fechar",
    "SAVE PS2 (icon.sys)",
    "TEXTO",
    "Titulo OSDSYS do Save:",
    "Pasta de Save PS2 valida. Use [X] para abrir arquivos.",
    "[O] Fechar",
    "[X] Text/Hex [#] Editar [L2/R2] Pagina [Sel] Tela Cheia [O] Sair",
    "[X] Abrir   [O] Voltar   [#] Marcar   [^] Menu Acoes   [Start] Colar   [Select] 1/2 Paineis",
    "Use [X] para abrir pastas ou [^] para acoes.",
    "(Pasta vazia)",
    "Editar Texto",
    "Novo Arquivo Texto",
    "Abrir Caminho Externo...",
    "Copiar",
    "Recortar (Mover)",
    "Colar aqui",
    "Nova Pasta",
    "Renomear",
    "Excluir",
    "Marcar / Limpar todos",
    "Atualizar dispositivos",
    "Info do Hardware PS2",
    "Formatar Memory Card 1 (mc0:)",
    "Formatar Memory Card 2 (mc1:)",
    "Montar Pendrive USB (mass:)",
    "Inicializar HD Interno (hdd0:)",
    "Formatar HD Interno em APA (hdd0:)",
    "Desmontar Particao (pfs0:)",
    "Alternar 1 / 2 Paineis",
    "Idioma Interface (PT-BR/ENG/ESP)",
    "Resolucao Video PS2",
    "Abrir Caminho Externo...",
];

const EN: [&str; TEXT_COUNT] = [
    "/ (PS2 Devices)",
    "MISC/  System Tools",
    "ACTIONS",
    "[X] Run           [O / ^] Close",
    "PS2 SAVE (icon.sys)",
    "TEXT",
    "OSDSYS Save Title:",
    "Valid PS2 Save folder. Press [X] on the folder to open files.",
    "[O] Close",
    "[X] Text/Hex [#] Edit [L2/R2] Page [Sel] Fullscreen [O] Exit",
    "[X] Open    [O] Back     [#] Mark     [^] Actions     [Start] Paste   [Select] 1/2 Panes",
    "Press [X] to open folders or [^] for actions.",
    "(Empty folder)",
    "Edit Text",
    "New Text File",
    "Open External Path...",
    "Copy",
    "Cut (Move)",
    "Paste here",
    "New Folder",
    "Rename",
    "Delete",
    "Mark / Clear all",
    "Refresh devices",
    "PS2 Hardware Info",
    "Format Memory Card 1 (mc0:)",
    "Format Memory Card 2 (mc1:)",
    "Mount USB Drive (mass:)",
    "Init Internal HDD (hdd0:)",
    "Format Internal HDD to APA (hdd0:)",
    "Unmount Partition (pfs0:)",
    "Toggle 1 / 2 Panes",
    "UI Language (PT-BR/ENG/ESP)",
    "PS2 Video Resolution",
    "Open External Path...",
];

const ES: [&str; TEXT_COUNT] = [
    "/ (Dispositivos PS2)",
    "MISC/  Herramientas",
    "ACCIONES",
    "[X] Ejecutar      [O / ^] Cerrar",
    "SAVE PS2 (icon.sys)",
    "TEXTO",
    "Titulo OSDSYS del Save:",
    "Carpeta de Save PS2 valida. Pulsa [X] para abrir archivos.",
    "[O] Cerrar",
    "[X] Text/Hex [#] Editar [L2/R2] Pagina [Sel] Pant. Comp. [O] Salir",
    "[X] Abrir   [O] Volver   [#] Marcar   [^] Acciones    [Start] Pegar   [Select] 1/2 Paneles",
    "Pulsa [X] para abrir carpetas o [^] para acciones.",
    "(Carpeta vacia)",
    "Editar Texto",
    "Nuevo Archivo Texto",
    "Abrir Ruta Externa...",
    "Copiar",
    "Cortar (Mover)",
    "Pegar aqui",
    "Nueva Carpeta",
    "Renombrar",
    "Eliminar",
    "Marcar / Limpiar todo",
    "Actualizar dispositivos",
    "Info Hardware PS2",
    "Formatear Memory Card 1 (mc0:)",
    "Formatear Memory Card 2 (mc1:)",
    "Montar Pendrive USB (mass:)",
    "Iniciar Disco Interno (hdd0:)",
    "Formatear Disco Interno APA (hdd0:)",
    "Desmontar Particion (pfs0:)",
    "Alternar 1 / 2 Paneles",
    "Idioma Interfaz (PT-BR/ENG/ESP)",
    "Resolucion Video PS2",
    "Abrir Ruta Externa...",
];

pub struct LangStore {
    pub active: UiLang,
    pub has_custom: bool,
    custom_buf: [u8; 3072],
    custom_used: usize,
    custom_spans: [(u16, u16); TEXT_COUNT],
}

impl LangStore {
    pub const fn new() -> Self {
        Self {
            active: UiLang::PtBr,
            has_custom: false,
            custom_buf: [0; 3072],
            custom_used: 0,
            custom_spans: [(0, 0); TEXT_COUNT],
        }
    }

    pub fn t(&self, id: TextId) -> &str {
        if matches!(self.active, UiLang::Custom) && self.has_custom {
            let (off, len) = self.custom_spans[id as usize];
            if len > 0 {
                let s = off as usize;
                let e = (s + len as usize).min(self.custom_used);
                if let Ok(text) = core::str::from_utf8(&self.custom_buf[s..e]) {
                    return text;
                }
            }
        }
        id.by_index(self.active)
    }

    pub fn load_external_lang_ini(&mut self, raw: &[u8]) -> usize {
        self.custom_used = 0;
        self.custom_spans = [(0, 0); TEXT_COUNT];
        let body = strip_utf8_bom(raw);
        let mut loaded = 0usize;

        for raw_line in body.split(|&b| b == b'\n') {
            let line = trim_cr_ws(raw_line);
            if line.is_empty() || line[0] == b'#' || line[0] == b';' || line[0] == b'[' {
                continue;
            }
            let Some(eq) = line.iter().position(|&b| b == b'=') else {
                continue;
            };
            let key_bytes = trim_cr_ws(&line[..eq]);
            let val_bytes = trim_cr_ws(&line[eq + 1..]);
            let Ok(key_str) = core::str::from_utf8(key_bytes) else {
                continue;
            };
            if let Some(idx) = find_text_id_index(key_str) {
                let avail = self.custom_buf.len().saturating_sub(self.custom_used);
                if avail == 0 || val_bytes.is_empty() {
                    continue;
                }
                let start = self.custom_used;
                let n = decode_display_ascii(val_bytes, &mut self.custom_buf[start..start + avail]);
                if n > 0 {
                    self.custom_spans[idx] = (start as u16, n as u16);
                    self.custom_used += n;
                    loaded += 1;
                }
            }
        }
        self.has_custom = loaded > 0;
        loaded
    }
}

fn find_text_id_index(key: &str) -> Option<usize> {
    let ids = [
        TextId::DevRootHeader,
        TextId::MiscHeader,
        TextId::ActionMenuTitle,
        TextId::ActionCloseHint,
        TextId::PreviewModeSave,
        TextId::PreviewModeText,
        TextId::SaveTitleLabel,
        TextId::SaveOpenHint,
        TextId::PreviewHintSave,
        TextId::PreviewHintMain,
        TextId::FooterBar,
        TextId::StatusReady,
        TextId::EmptyFolder,
        TextId::ActEdit,
        TextId::ActNewFile,
        TextId::ActOpenExt,
        TextId::ActCopy,
        TextId::ActCut,
        TextId::ActPaste,
        TextId::ActNewFolder,
        TextId::ActRename,
        TextId::ActDelete,
        TextId::ActMarkAll,
        TextId::ActRefresh,
        TextId::MiscHwInfo,
        TextId::MiscFmt0,
        TextId::MiscFmt1,
        TextId::MiscUsb,
        TextId::MiscHdd,
        TextId::MiscFmtHdd,
        TextId::MiscUmountPfs,
        TextId::MiscDualPane,
        TextId::MiscLang,
        TextId::MiscRes,
        TextId::MiscOpenExt,
    ];
    for id in ids {
        if id.ini_key().eq_ignore_ascii_case(key) {
            return Some(id as usize);
        }
    }
    None
}

fn trim_cr_ws(mut b: &[u8]) -> &[u8] {
    while let Some(&first) = b.first() {
        if matches!(first, b' ' | b'\t' | b'\r') {
            b = &b[1..];
        } else {
            break;
        }
    }
    while let Some(&last) = b.last() {
        if matches!(last, b' ' | b'\t' | b'\r') {
            b = &b[..b.len() - 1];
        } else {
            break;
        }
    }
    b
}
