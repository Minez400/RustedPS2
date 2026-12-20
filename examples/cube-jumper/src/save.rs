//! Persistencia de recordes, medalhas e preferencias via `ps2::mc::{probe_mc_port, save_slot, load_slot}`.

use ps2::mc::{probe_mc_port, McPort};
use ps2::prelude::{SaveBackend, SaveSlot};

use crate::levels::{LEVELS, LEVEL_COUNT};

const SLOT_ID: &str = "BASCUS-99100CUBE";
const SAVE_VERSION_V1: u16 = 1;
const SAVE_VERSION_V2: u16 = 2;
const SAVE_V1_BYTES: usize = LEVEL_COUNT * 8;
// v2: per level (best_time_tenths: u32, best_crystals: u32, best_medal: u8, pad[3]) + prefs (4B)
const SAVE_V2_BYTES: usize = LEVEL_COUNT * 12 + 4;

const CUBE_JUMPER_ICON: &[u8] = include_bytes!("cube_jumper.ico");

#[inline]
const fn slot() -> SaveSlot<'static> {
    SaveSlot::new(SLOT_ID)
        .title("Cube Jumper", "Recordes PS2")
        .icon_bytes(CUBE_JUMPER_ICON)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StorageStatus {
    Mc0Saved,
    Mc1Saved,
    HostSaved,
    Mc0Ready,
    Mc1Ready,
    Unavailable,
}

impl StorageStatus {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Mc0Saved => "MC0 OK",
            Self::Mc1Saved => "MC1 OK",
            Self::HostSaved => "HOST OK",
            Self::Mc0Ready => "MC0 PRONTO",
            Self::Mc1Ready => "MC1 PRONTO",
            Self::Unavailable => "SEM MC",
        }
    }

    pub fn win_label(self) -> &'static str {
        match self {
            Self::Mc0Saved => "Progresso salvo no Memory Card 1 (mc0:)",
            Self::Mc1Saved => "Progresso salvo no Memory Card 2 (mc1:)",
            Self::HostSaved => "Progresso salvo em host: (PCSX2)",
            Self::Mc0Ready => "Memory Card 1 pronto (pressione Salvar)",
            Self::Mc1Ready => "Memory Card 2 pronto (pressione Salvar)",
            Self::Unavailable => "Memory Card nao detectado",
        }
    }

    pub fn is_available(self) -> bool {
        !matches!(self, Self::Unavailable)
    }
}

#[derive(Clone, Copy)]
pub struct SavePrefs {
    pub muted: bool,
    pub cam_sens_idx: usize,
    pub fog_enabled: bool,
    pub invert_cam_x: bool,
}

impl Default for SavePrefs {
    fn default() -> Self {
        Self {
            muted: false,
            cam_sens_idx: 1,
            fog_enabled: true,
            invert_cam_x: false,
        }
    }
}

#[derive(Clone, Copy)]
pub struct SaveData {
    pub best_time: [f32; LEVEL_COUNT],
    pub best_crystals: [u32; LEVEL_COUNT],
    pub best_medal: [u8; LEVEL_COUNT],
    pub prefs: SavePrefs,
    pub status: StorageStatus,
    pub toast_timer: f32,
    pub toast_msg: &'static str,
}

impl SaveData {
    pub fn load_or_default() -> Self {
        let mut data = Self {
            best_time: [0.0; LEVEL_COUNT],
            best_crystals: [0; LEVEL_COUNT],
            best_medal: [0; LEVEL_COUNT],
            prefs: SavePrefs::default(),
            status: StorageStatus::Unavailable,
            toast_timer: 0.0,
            toast_msg: "",
        };

        // 1. Leitura unica suportando v2 e migracao automatica de saves antigos v1 (`mc0:` -> `mc1:` -> `host:`).
        let mut buf = [0u8; SAVE_V2_BYTES];
        if let Ok((ver, n, backend)) = slot().load_any(&mut buf) {
            if ver == SAVE_VERSION_V2 && n == SAVE_V2_BYTES {
                data.decode_v2(&buf);
                data.status = backend_to_saved(backend);
                return data;
            }
            if ver == SAVE_VERSION_V1 && n == SAVE_V1_BYTES {
                let mut v1 = [0u8; SAVE_V1_BYTES];
                v1.copy_from_slice(&buf[..SAVE_V1_BYTES]);
                data.decode_v1(&v1);
                data.status = backend_to_saved(backend);
                return data;
            }
        }

        // 3. Mesmo sem arquivo ainda, sonda se ha Memory Card formatado pronto em mc0:/mc1:.
        if probe_mc_port(McPort::SLOT0).is_some() {
            data.status = StorageStatus::Mc0Ready;
        } else if probe_mc_port(McPort::SLOT1).is_some() {
            data.status = StorageStatus::Mc1Ready;
        }
        data
    }

    fn decode_v1(&mut self, buf: &[u8; SAVE_V1_BYTES]) {
        let mut i = 0;
        while i < LEVEL_COUNT {
            let off = i * 8;
            let tenths = u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]);
            let cryst = u32::from_le_bytes([buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7]]);
            self.best_time[i] = (tenths as f32) * 0.1;
            self.best_crystals[i] = cryst;
            self.best_medal[i] = LEVELS[i].medals.evaluate(self.best_time[i]);
            i += 1;
        }
    }

    fn decode_v2(&mut self, buf: &[u8; SAVE_V2_BYTES]) {
        let mut i = 0;
        while i < LEVEL_COUNT {
            let off = i * 12;
            let tenths = u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]);
            let cryst = u32::from_le_bytes([buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7]]);
            self.best_time[i] = (tenths as f32) * 0.1;
            self.best_crystals[i] = cryst;
            self.best_medal[i] = buf[off + 8].min(3);
            i += 1;
        }
        let p_off = LEVEL_COUNT * 12;
        let flags = buf[p_off];
        self.prefs.muted = (flags & 0x01) != 0;
        self.prefs.fog_enabled = (flags & 0x02) != 0;
        self.prefs.invert_cam_x = (flags & 0x04) != 0;
        self.prefs.cam_sens_idx = (buf[p_off + 1] as usize).min(2);
    }

    fn encode_v2(&self) -> [u8; SAVE_V2_BYTES] {
        let mut raw = [0u8; SAVE_V2_BYTES];
        let mut i = 0;
        while i < LEVEL_COUNT {
            let off = i * 12;
            let tenths = (self.best_time[i].max(0.0) * 10.0 + 0.5) as u32;
            raw[off..off + 4].copy_from_slice(&tenths.to_le_bytes());
            raw[off + 4..off + 8].copy_from_slice(&self.best_crystals[i].to_le_bytes());
            raw[off + 8] = self.best_medal[i].min(3);
            i += 1;
        }
        let p_off = LEVEL_COUNT * 12;
        let mut flags = 0u8;
        if self.prefs.muted {
            flags |= 0x01;
        }
        if self.prefs.fog_enabled {
            flags |= 0x02;
        }
        if self.prefs.invert_cam_x {
            flags |= 0x04;
        }
        raw[p_off] = flags;
        raw[p_off + 1] = self.prefs.cam_sens_idx.min(2) as u8;
        raw
    }

    pub fn tick_toast(&mut self, dt: f32) {
        if self.toast_timer > 0.0 {
            self.toast_timer = (self.toast_timer - dt).max(0.0);
        }
    }

    /// Atualiza recordes ao concluir fase e sempre persiste no Memory Card (`mc0:` / `mc1:` / `host:`).
    pub fn record_clear(&mut self, level_idx: usize, elapsed: f32, crystals: u32) -> (bool, u8) {
        if level_idx >= LEVEL_COUNT {
            return (false, 0);
        }
        let medal = LEVELS[level_idx].medals.evaluate(elapsed);
        let mut improved = false;
        if self.best_time[level_idx] <= 0.0 || elapsed < self.best_time[level_idx] {
            self.best_time[level_idx] = elapsed;
            improved = true;
        }
        if crystals > self.best_crystals[level_idx] {
            self.best_crystals[level_idx] = crystals;
            improved = true;
        }
        if medal > self.best_medal[level_idx] {
            self.best_medal[level_idx] = medal;
            improved = true;
        }
        let _ = self.write_to_mc();
        (improved, medal)
    }

    /// Atualiza melhor contagem de cristais mesmo antes de concluir a fase.
    pub fn record_crystals(&mut self, level_idx: usize, crystals: u32) -> bool {
        if level_idx >= LEVEL_COUNT || crystals <= self.best_crystals[level_idx] {
            return false;
        }
        self.best_crystals[level_idx] = crystals;
        self.write_to_mc()
    }

    pub fn save_prefs(&mut self, prefs: SavePrefs) -> bool {
        self.prefs = prefs;
        self.write_to_mc()
    }

    pub fn write_to_mc(&mut self) -> bool {
        let raw = self.encode_v2();
        match slot().save(SAVE_VERSION_V2, &raw) {
            Ok(backend) => {
                self.status = backend_to_saved(backend);
                self.toast_msg = match backend {
                    SaveBackend::Mc0 => "SALVO EM MC0: OK!",
                    SaveBackend::Mc1 => "SALVO EM MC1: OK!",
                    SaveBackend::Host => "SALVO EM HOST: OK!",
                };
                self.toast_timer = 2.6;
                true
            }
            Err(_) => {
                self.toast_msg = "FALHA AO SALVAR (INSIRA MC0)";
                self.toast_timer = 2.8;
                false
            }
        }
    }
}

#[inline]
fn backend_to_saved(b: SaveBackend) -> StorageStatus {
    match b {
        SaveBackend::Mc0 => StorageStatus::Mc0Saved,
        SaveBackend::Mc1 => StorageStatus::Mc1Saved,
        SaveBackend::Host => StorageStatus::HostSaved,
    }
}

pub fn medal_label(medal: u8) -> &'static str {
    match medal {
        3 => "OURO",
        2 => "PRATA",
        1 => "BRONZE",
        _ => "---",
    }
}
