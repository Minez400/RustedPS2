//! Project-wide configuration settings, multi-scene tabs, and entity script parameter bindings.

pub use ps2_hal::gs_priv::Resolution;
use ps2_hal::mem::{EE_DEVKIT_RAM_BYTES, EE_MAIN_RAM_BYTES};

use crate::project::SceneSnapshot;

/// Selectable PlayStation 2 EE main RDRAM memory size profile for hardware budget simulation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EeRamProfile {
    #[default]
    Retail32Mb,
    System246_64Mb,
    DevKit128Mb,
}

impl EeRamProfile {
    pub const ALL: [Self; 3] = [Self::Retail32Mb, Self::System246_64Mb, Self::DevKit128Mb];

    pub const fn total_bytes(self) -> usize {
        match self {
            Self::Retail32Mb => EE_MAIN_RAM_BYTES,
            Self::System246_64Mb => 64 * 1024 * 1024,
            Self::DevKit128Mb => EE_DEVKIT_RAM_BYTES,
        }
    }

    pub const fn total_mb(self) -> u32 {
        (self.total_bytes() / (1024 * 1024)) as u32
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Retail32Mb => "32 MB Retail PS2",
            Self::System246_64Mb => "64 MB System 246 / Arcade",
            Self::DevKit128Mb => "128 MB DevKit / PCSX2 Mode",
        }
    }

    pub const fn toml_value(self) -> &'static str {
        match self {
            Self::Retail32Mb => "32mb",
            Self::System246_64Mb => "64mb",
            Self::DevKit128Mb => "128mb",
        }
    }

    pub fn from_toml_value(raw: &str) -> Self {
        let s = raw.trim().to_ascii_lowercase();
        if s.contains("128") || s.contains("devkit") {
            Self::DevKit128Mb
        } else if s.contains("64") || s.contains("246") {
            Self::System246_64Mb
        } else {
            Self::Retail32Mb
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptParam {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NamedScene {
    pub name: String,
    pub snapshot: SceneSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectSettings {
    pub default_resolution: Resolution,
    pub fb_16bit: bool,
    pub flicker_filter: bool,
    pub ee_ram_profile: EeRamProfile,
    pub title_id: String,
    pub initial_scene: String,
    pub collision_layers: [String; 8],
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            default_resolution: Resolution::Ntsc640x448,
            fb_16bit: false,
            flicker_filter: true,
            ee_ram_profile: EeRamProfile::Retail32Mb,
            title_id: "SLUS_999.00".into(),
            initial_scene: "Scene_Main".into(),
            collision_layers: [
                "L0:Background".into(),
                "L1:World3D".into(),
                "L2:Actors".into(),
                "L3:Effects".into(),
                "L4:HudBack".into(),
                "L5:HudMid".into(),
                "L6:HudFront".into(),
                "L7:Debug".into(),
            ],
        }
    }
}
