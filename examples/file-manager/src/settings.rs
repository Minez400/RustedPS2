//! Persistent `file-manager` settings (`LANG` + curated PCSX2/PS2-safe `RES` presets) in `SETTINGS.INI`.

use ps2::screen::Resolution;

use crate::i18n::UiLang;
use crate::vfs_ops::{fmt_into, make_dir, DeviceKind, VfsReader, VfsWriter};

#[derive(Clone, Copy)]
pub struct ResOption {
    pub res: Resolution,
    pub key: &'static str,
    pub label: &'static str,
}

/// Curated PS2 resolutions verified without VESA/PCSX2 viewport cropping.
pub const FM_RESOLUTIONS: [ResOption; 8] = [
    ResOption {
        res: Resolution::Ntsc640x448,
        key: "640x448i",
        label: "640x448i (NTSC Padrao)",
    },
    ResOption {
        res: Resolution::Ntsc640x448Progressive,
        key: "640x448p",
        label: "640x448p (480p Prog)",
    },
    ResOption {
        res: Resolution::Dtv480p640x480,
        key: "640x480p",
        label: "640x480p (480p Full)",
    },
    ResOption {
        res: Resolution::Dtv480p720x480,
        key: "720x480p",
        label: "720x480p (16:9 Wide)",
    },
    ResOption {
        res: Resolution::Dtv720p,
        key: "720p",
        label: "720p (640x360 16:9)",
    },
    ResOption {
        res: Resolution::Dtv1080i,
        key: "1080i",
        label: "1080i (960x540 16:9)",
    },
    ResOption {
        res: Resolution::Pal640x512,
        key: "pal",
        label: "640x512i (PAL 50Hz)",
    },
    ResOption {
        res: Resolution::Vga640x480,
        key: "vga",
        label: "640x480p (VGA 60Hz)",
    },
];

#[derive(Clone, Copy, Default)]
pub struct SavedSettings {
    pub lang: Option<UiLang>,
    pub res_idx: Option<usize>,
}

pub fn find_res_index(key: &str) -> Option<usize> {
    let trimmed = key.trim();
    for (i, opt) in FM_RESOLUTIONS.iter().enumerate() {
        if opt.key.eq_ignore_ascii_case(trimmed) || opt.res.label().eq_ignore_ascii_case(trimmed) {
            return Some(i);
        }
    }
    None
}

pub fn parse_settings_ini(text: &str) -> SavedSettings {
    let mut out = SavedSettings::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key.eq_ignore_ascii_case("LANG") {
            out.lang = UiLang::from_code(val);
        } else if key.eq_ignore_ascii_case("RES") || key.eq_ignore_ascii_case("RESOLUTION") {
            out.res_idx = find_res_index(val);
        }
    }
    out
}

pub fn load_settings_ini() -> SavedSettings {
    let candidates = ["mc0:/RUSTEDPS2/SETTINGS.INI", "host:SETTINGS.INI"];
    for path in candidates {
        if let Ok((_, mut rdr)) = VfsReader::open_external(path) {
            let mut buf = [0u8; 256];
            if let Ok(n) = rdr.read_chunk(&mut buf) {
                if let Ok(text) = core::str::from_utf8(&buf[..n]) {
                    return parse_settings_ini(text);
                }
            }
        }
    }
    SavedSettings::default()
}

pub fn save_settings_ini(lang: UiLang, res_idx: usize) -> Result<&'static str, &'static str> {
    let res_key = FM_RESOLUTIONS
        .get(res_idx)
        .map(|r| r.key)
        .unwrap_or(FM_RESOLUTIONS[0].key);
    let mut cfg = [0u8; 96];
    let payload = fmt_into(
        &mut cfg,
        format_args!("LANG={}\nRES={}\n", lang.code(), res_key),
    );
    let bytes = payload.as_bytes();

    if let Ok(mut w) = VfsWriter::create(DeviceKind::Mc0, "RUSTEDPS2/SETTINGS.INI") {
        if w.write_all(bytes).is_ok() {
            return Ok("mc0:/RUSTEDPS2/SETTINGS.INI");
        }
    } else {
        let _ = make_dir(DeviceKind::Mc0, "RUSTEDPS2");
        if let Ok(mut w) = VfsWriter::create(DeviceKind::Mc0, "RUSTEDPS2/SETTINGS.INI") {
            if w.write_all(bytes).is_ok() {
                return Ok("mc0:/RUSTEDPS2/SETTINGS.INI");
            }
        }
    }

    if let Ok(mut w) = VfsWriter::create(DeviceKind::Host, "SETTINGS.INI") {
        if w.write_all(bytes).is_ok() {
            return Ok("host:SETTINGS.INI");
        }
    }

    Err("Falha ao salvar SETTINGS.INI (MC0/HOST).")
}
