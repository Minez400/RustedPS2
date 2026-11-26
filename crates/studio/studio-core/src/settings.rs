//! Project-wide configuration settings, multi-scene tabs, and entity script parameter bindings.

pub use ps2_hal::gs_priv::Resolution;

use crate::project::SceneSnapshot;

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
