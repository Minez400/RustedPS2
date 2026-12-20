//! Memory Card (`mc0:`/`mc1:`) and `host:` persistence for Dino Runner high score & settings.

use ps2::mc::{probe_mc_port, McPort, McRpcError, McType, SaveBackend, SaveSlot};

const SLOT_ID: &str = "BASCUS-99102DINO";
const SAVE_VERSION: u16 = 1;
const PAYLOAD_BYTES: usize = 12;

/// Detected or active storage status for HUD/menu display.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StorageStatus {
    Mc0Saved,
    Mc1Saved,
    HostSaved,
    Mc0Ready,
    Mc1Ready,
    Unavailable(&'static str),
    IoError(i32),
}

impl StorageStatus {
    pub const fn from_saved(backend: SaveBackend) -> Self {
        match backend {
            SaveBackend::Mc0 => Self::Mc0Saved,
            SaveBackend::Mc1 => Self::Mc1Saved,
            SaveBackend::Host => Self::HostSaved,
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Mc0Saved => "MC0 OK",
            Self::Mc0Ready => "MC0",
            Self::Mc1Saved => "MC1 OK",
            Self::Mc1Ready => "MC1",
            Self::HostSaved => "HOST OK",
            Self::Unavailable(reason) => reason,
            Self::IoError(_) => "MC:IO",
        }
    }
}

/// Persistent player data saved via CRC32-framed `SaveSlot`.
#[derive(Clone, Copy)]
pub struct DinoSaveData {
    pub high_score: u32,
    pub total_runs: u32,
    pub theme_mode: u8,
    pub muted: bool,
}

impl DinoSaveData {
    pub const fn default_new() -> Self {
        Self {
            high_score: 0,
            total_runs: 0,
            theme_mode: 0,
            muted: false,
        }
    }

    fn encode(self) -> [u8; PAYLOAD_BYTES] {
        let mut out = [0u8; PAYLOAD_BYTES];
        out[0..4].copy_from_slice(&self.high_score.to_le_bytes());
        out[4..8].copy_from_slice(&self.total_runs.to_le_bytes());
        out[8] = self.theme_mode;
        out[9] = u8::from(self.muted);
        out
    }

    fn decode(buf: &[u8]) -> Option<Self> {
        if buf.len() < PAYLOAD_BYTES {
            return None;
        }
        let high_score = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
        let total_runs = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
        let theme_mode = buf[8].min(2);
        let muted = buf[9] != 0;
        Some(Self {
            high_score: high_score.min(99_999),
            total_runs,
            theme_mode,
            muted,
        })
    }
}

const DINO_ICON: &[u8] = include_bytes!("dino.ico");

const fn slot() -> SaveSlot<'static> {
    SaveSlot::new(SLOT_ID)
        .title("Dino Runner", "RustedPS2")
        .icon_bytes(DINO_ICON)
}

/// Loads saved record & preferences from `mc0:`, `mc1:`, or `host:`.
/// If no save file exists yet, probes `mc0:` / `mc1:` so formatted cards show `MC0`/`MC1`.
pub fn load_save() -> (DinoSaveData, StorageStatus) {
    let mut buf = [0u8; 32];
    if let Ok((ver, n, backend)) = slot().load_any(&mut buf) {
        if ver == SAVE_VERSION {
            if let Some(data) = DinoSaveData::decode(&buf[..n]) {
                return (data, StorageStatus::from_saved(backend));
            }
        }
    }
    if probe_mc_port(McPort::SLOT0).is_some() {
        return (DinoSaveData::default_new(), StorageStatus::Mc0Ready);
    }
    if probe_mc_port(McPort::SLOT1).is_some() {
        return (DinoSaveData::default_new(), StorageStatus::Mc1Ready);
    }
    let status = match McPort::SLOT0.init() {
        Err(McRpcError::BindFailed) => StorageStatus::Unavailable("MC:BIND"),
        Err(McRpcError::IoFailure(code)) => StorageStatus::IoError(code),
        Err(_) => StorageStatus::Unavailable("MC:INIT"),
        Ok(_) => match McPort::SLOT0.info() {
            Ok(info) if info.card_type == McType::NoCard => StorageStatus::Unavailable("SEM MC"),
            Ok(info) if info.card_type == McType::Ps1 => StorageStatus::Unavailable("MC:PS1"),
            Ok(info) if !info.formatted => StorageStatus::Unavailable("MC:UNFMT"),
            Ok(_) => StorageStatus::Unavailable("MC:INFO"),
            Err(McRpcError::ChangedCard) => StorageStatus::Unavailable("MC:CHG"),
            Err(McRpcError::Unformatted) => StorageStatus::Unavailable("MC:UNFMT"),
            Err(McRpcError::IoFailure(code)) => StorageStatus::IoError(code),
            Err(_) => StorageStatus::Unavailable("MC:ERR"),
        },
    };
    (DinoSaveData::default_new(), status)
}

/// Persists record & preferences; only called on Game Over or settings change.
pub fn write_save(data: DinoSaveData) -> Option<StorageStatus> {
    let payload = data.encode();
    slot().save(SAVE_VERSION, &payload).ok().map(StorageStatus::from_saved)
}
